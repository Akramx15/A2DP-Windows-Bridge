//! The Bluetooth stack the core runs: the one place that names it. The rest
//! of the core keeps the stack as `Arc<dyn Host>` and calls bt-api's roles.
//! What a stack is started with is bt-config's [`HostConfig`]; the transport
//! goes with it, as bt-hci's `TransportSource`.
//!
//! There are two stacks. BTstack (bt-host) exists on Windows only and is the
//! one that runs there. BlueCaster's own (bt-stack-host) is the only one on
//! other systems; on Windows the environment variable BLUECASTER_STACK=rust
//! chooses it, for development and the emulator.
//!
//! The functions below the start are calls only BTstack has. They go to
//! bt-host on Windows, whichever stack runs: BTstack reads what they set
//! when it starts, and tells nothing while it never ran. Elsewhere they give
//! the answer that fits a stack without the feature.

use std::any::Any;
use std::sync::{Arc, OnceLock};

use bt_api::{FirmwareFailure, Host, InitFailure};
use bt_chips::probe::ProbeReport;
use bt_chips::script::Script;
use bt_chips::{broadcom, chips, realtek_btnic};
use bt_config::HostConfig;
use bt_config::afh::ControllerHistory;
use bt_hci::UsbNeeds;
use bt_stack_host::{ChannelChoice, ChannelChooser, ChipFirmware, Firmware, StackHost};
use hci_transport::{Transport, TransportConfig};
use media_queue::LinkStats;

/// "rust": BlueCaster's own stack instead of BTstack
#[cfg(windows)]
const STACK_VARIABLE: &str = "BLUECASTER_STACK";

/// A stack to start and the transport it runs on
pub struct StackConfig {
    pub host: HostConfig,
    pub transport: Transport,
}

/// Whether BlueCaster's own stack runs: the only place that decides it
#[cfg(windows)]
fn own_stack() -> bool {
    static OWN: OnceLock<bool> = OnceLock::new();
    *OWN.get_or_init(|| match std::env::var(STACK_VARIABLE).as_deref() {
        Ok("rust") => true,
        Ok("") | Err(_) => false,
        Ok(other) => {
            tracing::warn!("{STACK_VARIABLE}={other}: unknown, BTstack runs");
            false
        }
    })
}

#[cfg(not(windows))]
fn own_stack() -> bool {
    true
}

/// Starts the stack and waits until HCI works
pub fn start(config: StackConfig, stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    if own_stack() {
        tracing::info!("Bluetooth stack: BlueCaster's own");
        return start_own(config, stats);
    }
    start_btstack(config, stats)
}

#[cfg(windows)]
fn start_btstack(config: StackConfig, stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    tracing::info!("Bluetooth stack: BTstack");
    Ok(Arc::new(bt_host::BtHost::start(config.host, Box::new(config.transport), stats)?))
}

#[cfg(not(windows))]
fn start_btstack(_config: StackConfig, _stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    Err(InitFailure::NotSupported)
}

/// What BlueCaster's own stack lacks for this adapter; None: it can start
fn missing_for(config: &StackConfig) -> Option<&'static str> {
    if matches!(config.transport.config, TransportConfig::SharedRadio { .. }) {
        return Some("it does not share an adapter with Windows");
    }
    // The system's driver loaded its firmware, whatever the chip
    if matches!(config.transport.config, TransportConfig::SystemController(_)) {
        return None;
    }
    // Their loader is BTstack's (the Realtek chips of its table). One the
    // table is not there to name is found out once it runs (StackHost).
    (config.host.realtek_pid != 0 || config.host.realtek_files.is_some())
        .then_some("it cannot load the firmware of this Realtek adapter")
}

/// The loader the adapter's chip needs, in the order bt-host asks
fn chip_firmware(host: &HostConfig) -> Option<ChipFirmware> {
    if host.intel_loader {
        return Some(ChipFirmware::Intel);
    }
    if host.mediatek_loader {
        return Some(ChipFirmware::MediaTek);
    }
    if host.qualcomm_loader {
        return Some(ChipFirmware::Qualcomm);
    }
    if host.atheros_loader {
        return Some(ChipFirmware::Atheros);
    }
    if let Some((chip, file)) =
        host.realtek_driver_chip.and_then(|(vid, pid)| realtek_btnic::adapter_chip(vid, pid, realtek_usb_firmware()))
    {
        return Some(ChipFirmware::RealtekDriver { chip, file });
    }
    let patched = host.broadcom_ids.iter().any(|&(vid, pid)| broadcom::patch_files(vid, pid).is_some());
    patched.then(|| ChipFirmware::Broadcom { marks: host.broadcom_marks.clone() })
}

/// What the adapter needs before the stack can use it. None for a virtual
/// controller, and for one the system's driver set up.
fn firmware(host: &HostConfig, transport: &TransportConfig) -> Option<Firmware> {
    if !matches!(transport, TransportConfig::Usb(_)) {
        return None;
    }
    let beside_the_program = || std::env::current_exe().ok()?.parent().map(|d| d.to_path_buf());
    Some(Firmware {
        chip: chip_firmware(host)?,
        dir: host.firmware_dir.clone().or_else(beside_the_program).unwrap_or_default(),
        adapter: host.firmware_adapter,
        progress: host.on_loader.clone(),
    })
}

fn start_own(config: StackConfig, stats: Arc<LinkStats>) -> Result<Arc<dyn Host>, InitFailure> {
    if let Some(why) = missing_for(&config) {
        tracing::error!("this Bluetooth adapter is not supported by BlueCaster's own stack yet: {why}");
        return Err(InitFailure::NotSupported);
    }
    let StackConfig { host, transport } = config;
    let firmware = firmware(&host, &transport.config);
    // No voice yet. The adapter of a loader opens whatever class it names.
    let usb = UsbNeeds {
        sco: false,
        known: host.firmware_adapter.into_iter().collect(),
        mediatek: chips::mediatek_usb_ids().collect(),
    };
    let channels = host.afh.map(|mut source| {
        // This stack does not read the controller's own channel map
        let history = ControllerHistory::default();
        let choose = move |policy: &str| {
            let c = source.classify(policy, &history)?;
            Some(ChannelChoice { map: c.map, usable: c.usable, avoided: c.avoided })
        };
        Box::new(choose) as Box<dyn ChannelChooser>
    });
    let config = bt_stack_host::HostConfig {
        local_name: host.local_name,
        link_key_file: host.link_key_file,
        media_payload_limit: host.media_payload_limit,
        capture: host.capture,
        a2dp: host.a2dp,
        channels,
        thread_priority: Some(|| raise_priority("Bluetooth stack thread")),
        firmware,
        usb,
    };
    Ok(Arc::new(StackHost::start(config, Box::new(transport), stats)?))
}

/// The chip probe in place of a start (`BtHost::probe`)
#[cfg(windows)]
pub fn probe(config: StackConfig) -> Result<ProbeReport, InitFailure> {
    bt_host::BtHost::probe(config.host, Box::new(config.transport))
}

#[cfg(not(windows))]
pub fn probe(_config: StackConfig) -> Result<ProbeReport, InitFailure> {
    Err(InitFailure::NotSupported)
}

/// A chip script in place of a start (`BtHost::run_script`)
#[cfg(windows)]
pub fn run_script(config: StackConfig, script: Script) -> Result<ProbeReport, InitFailure> {
    bt_host::BtHost::run_script(config.host, Box::new(config.transport), script)
}

#[cfg(not(windows))]
pub fn run_script(_config: StackConfig, _script: Script) -> Result<ProbeReport, InitFailure> {
    Err(InitFailure::NotSupported)
}

/// Raises the priority of the calling thread, whose name it gets for the log
type PriorityHook = fn(&'static str) -> Box<dyn Any>;

static PRIORITY_HOOK: OnceLock<PriorityHook> = OnceLock::new();

/// The running stack's thread raises its priority with `hook`: every media
/// packet passes through it
pub fn set_thread_priority_hook(hook: PriorityHook) {
    let _ = PRIORITY_HOOK.set(hook);
    #[cfg(windows)]
    bt_host::set_runloop_priority_hook(|| raise_priority("BTstack thread"));
}

fn raise_priority(thread: &'static str) -> Box<dyn Any> {
    match PRIORITY_HOOK.get() {
        Some(raise) => raise(thread),
        None => Box::new(()),
    }
}

/// `hook` runs when a check in BTstack's C code fails, before the process
/// ends. BlueCaster's own stack has no such check: a bug there is a Rust
/// panic, which the program's panic hook reports.
pub fn set_check_failed_hook(hook: fn(&str)) {
    #[cfg(windows)]
    bt_host::set_check_failed_hook(hook);
    #[cfg(not(windows))]
    let _ = hook;
}

/// Why the last firmware loader failed. For a chip it has no loader for,
/// BlueCaster's own stack says [`InitFailure::NotSupported`] instead.
pub fn firmware_failure() -> Option<FirmwareFailure> {
    #[cfg(windows)]
    if !own_stack() {
        return bt_host::firmware_failure();
    }
    bt_stack_host::firmware_failure()
}

/// The adapter may go away now (the PC is going to sleep): BTstack then logs
/// the loss as information. BlueCaster's own stack logs it as an error; the
/// session waits for the resume either way.
pub fn expect_transport_loss(expected: bool) {
    #[cfg(windows)]
    bt_host::expect_transport_loss(expected);
    #[cfg(not(windows))]
    let _ = expected;
}

/// Asks classic devices for their LE keys. Nothing to set for BlueCaster's
/// own stack: it has no LE.
pub fn set_ctkd(enabled: bool) {
    #[cfg(windows)]
    bt_host::set_ctkd(enabled);
    #[cfg(not(windows))]
    let _ = enabled;
}

/// Which firmware each Realtek USB ID takes (VID, PID, firmware name): the
/// table is BTstack's own. Empty without it: no loader would use it.
pub fn realtek_usb_firmware() -> &'static [(u16, u16, &'static str)] {
    #[cfg(windows)]
    return bt_host::realtek_usb_firmware();
    #[cfg(not(windows))]
    &[]
}

/// Developer > Debug's command and register write for MediaTek controllers
#[cfg(windows)]
pub use bt_host::debug_command;

/// Developer > Debug's command and register write for MediaTek controllers:
/// their firmware loader is BTstack's, so nothing is sent without it
#[cfg(not(windows))]
pub mod debug_command {
    use bt_hci::ControlRequest;

    pub fn parse(_text: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }

    pub fn set(_packet: Option<Vec<u8>>) {}

    pub fn set_before_reset(_on: bool) {}

    pub fn set_iso_queue(_depth: u8) {}

    pub fn parse_register(_text: &str) -> Result<Option<ControlRequest>, String> {
        Ok(None)
    }

    pub fn set_register(_request: Option<ControlRequest>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(transport: TransportConfig) -> StackConfig {
        StackConfig {
            host: HostConfig::new(crate::a2dp_stack::setup()),
            transport: Transport { config: transport, on_shared_radio: None },
        }
    }

    #[test]
    fn the_own_stack_refuses_an_adapter_it_cannot_run() {
        let usb = || config(TransportConfig::Usb(Default::default()));
        assert_eq!(missing_for(&config(TransportConfig::Tcp("127.0.0.1:1".into()))), None);
        assert_eq!(missing_for(&usb()), None);
        let refused = |c: StackConfig| start_own(c, Arc::default()).err();
        let shared =
            TransportConfig::SharedRadio { adapter: "8087:0032".into(), peers: vec![], link: Default::default() };
        assert_eq!(refused(config(shared)), Some(InitFailure::NotSupported));
        let mut realtek = usb();
        realtek.host.realtek_pid = 0x8771;
        assert!(missing_for(&realtek).unwrap().contains("Realtek"));
        // The same adapter with the firmware of the system's driver
        let mut system = config(TransportConfig::SystemController("hci0".into()));
        system.host.realtek_pid = 0x8771;
        system.host.intel_loader = true;
        assert_eq!(missing_for(&system), None);
        assert!(firmware(&system.host, &system.transport.config).is_none());
        assert_eq!(refused(realtek), Some(InitFailure::NotSupported));
        let shown = crate::service::start_failure_message(InitFailure::NotSupported, None);
        assert_eq!(shown.key, "error.btstack_not_supported");
    }

    #[test]
    fn each_chip_gets_its_own_loader() {
        let usb = TransportConfig::Usb(Default::default());
        let mut host = HostConfig::new(crate::a2dp_stack::setup());
        assert!(firmware(&host, &usb).is_none(), "a chip that needs none");
        // A Broadcom adapter Broadcom's driver has no patch for
        host.broadcom_ids = vec![(0x1234, 0x5678)];
        assert!(chip_firmware(&host).is_none());
        host.mediatek_loader = true;
        host.firmware_adapter = Some((0x0E8D, 0x7925));
        assert!(matches!(chip_firmware(&host), Some(ChipFirmware::MediaTek)));
        assert_eq!(firmware(&host, &usb).unwrap().adapter, Some((0x0E8D, 0x7925)));
        assert!(firmware(&host, &TransportConfig::Tcp("127.0.0.1:1".into())).is_none(), "a virtual controller");
        host.intel_loader = true;
        assert!(matches!(chip_firmware(&host), Some(ChipFirmware::Intel)));
    }
}
