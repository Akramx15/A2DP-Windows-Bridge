//! os-api's roles on Linux, as far as std and the files in /proc reach. Each
//! call is one of:
//!
//! - answered (names, uptime, the process's cost, secrets, ...);
//! - nothing to do or to report, as only Windows has such a thing (the
//!   registry, the services' session): `unix`, shared with other systems;
//! - not there yet: an error, None or an empty list, never a made-up answer.

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use driver_info::usb::{UsbDevice, UsbNode};
use os_api::OsError;
use os_api::power::{PlanUsb, PowerSource, SleepCallback, SleepSetup, SleepWatch};
use os_api::process::ProAudio;
use os_api::radios::WindowsRadio;
use os_api::secrets::Scope;
use os_api::system::{Hive, RegValue, SecurityProduct, WindowsVersion};
use os_api::wifi::{AccessPoint, ScanError, WifiSurvey};

use crate::linux_text;
use crate::unix::{self, NOT_IMPLEMENTED, not_yet};

/// Linux, for the core
#[derive(Debug, Clone, Copy, Default)]
pub struct LinuxOs;

/// IMAGE_FILE_MACHINE_*, as os-api names a processor architecture
const MACHINE_X64: u16 = 0x8664;
const MACHINE_ARM64: u16 = 0xAA64;

/// A secret file and its folder: for this user alone
const SECRET_FILE: u32 = 0o600;
const SECRET_FOLDER: u32 = 0o700;

/// This process's cost so far. The file is made up in memory as it is read,
/// so this is quick enough while audio plays.
fn own_cost() -> Option<linux_text::Cost> {
    linux_text::cost(&fs::read_to_string("/proc/self/stat").ok()?)
}

/// Takes the other users' access to a secret file away, which a file copied
/// here from elsewhere may give
fn keep_private(path: &Path) -> io::Result<()> {
    let file = File::open(path)?;
    if file.metadata()?.permissions().mode() & 0o077 != 0 {
        file.set_permissions(Permissions::from_mode(SECRET_FILE))?;
    }
    Ok(())
}

/// Writes a new file that no other user can open at any moment
fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).mode(SECRET_FILE).open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

impl os_api::Adapters for LinuxOs {
    /// None yet
    fn usb_devices(&self, _probe_winusb: bool) -> Result<Vec<UsbDevice>, OsError> {
        Ok(Vec::new())
    }

    fn read_bd_addr(&self, _device_path: &str, _timeout: Duration) -> Result<[u8; 6], String> {
        Err(not_yet("reading an adapter's address").text)
    }

    /// None yet, as [`Self::usb_devices`]
    fn usb_nodes(&self) -> Vec<UsbNode> {
        Vec::new()
    }

    /// None yet, as [`Self::usb_devices`]
    fn device_power(&self, _instance_id: &str) -> Vec<(&'static str, u32)> {
        Vec::new()
    }
}

impl os_api::Input for LinuxOs {
    /// BlueCaster sends no volume key here
    fn volume_keys_in_flight(&self) -> bool {
        false
    }

    fn software_sas_policy(&self) -> Option<u32> {
        unix::software_sas_policy()
    }

    fn send_sas_as_service(&self) -> io::Result<()> {
        unix::send_sas_as_service()
    }
}

impl os_api::Names for LinuxOs {
    fn computer_name(&self) -> Option<String> {
        unix::one_line(&fs::read_to_string("/proc/sys/kernel/hostname").ok()?)
    }

    /// No installer asks for one
    fn setup_language(&self) -> Option<String> {
        None
    }

    fn preferred_ui_languages(&self) -> Vec<String> {
        linux_text::languages(|name| std::env::var(name).ok())
    }
}

impl os_api::Power for LinuxOs {
    /// Not there yet: systemd-logind tells of sleep, over D-Bus
    fn watch_sleep(&self, _callback: SleepCallback) -> Result<Box<dyn SleepWatch>, OsError> {
        Err(not_yet("sleep and resume notifications"))
    }

    /// Not known yet
    fn power_source(&self) -> PowerSource {
        PowerSource::default()
    }

    fn plan_usb(&self) -> PlanUsb {
        unix::plan_usb()
    }

    fn sleep_setup(&self) -> SleepSetup {
        unix::sleep_setup()
    }

    /// Zero if Linux does not say it
    fn uptime(&self) -> Duration {
        fs::read_to_string("/proc/uptime").ok().and_then(|t| linux_text::uptime(&t)).unwrap_or_default()
    }

    /// Not known yet
    fn since_last_wake(&self) -> Option<Duration> {
        None
    }
}

impl os_api::Process for LinuxOs {
    fn steady_moment(&self) -> (Instant, u64) {
        unix::steady_moment()
    }

    fn process_cpu_time(&self) -> Option<Duration> {
        own_cost().map(|c| c.cpu)
    }

    fn process_threads(&self) -> Option<u32> {
        own_cost().map(|c| c.threads)
    }

    fn timer_resolution(&self) -> Option<Duration> {
        unix::timer_resolution()
    }

    /// Nothing to opt out of: Linux does not slow a program down for having
    /// no window
    fn run_at_full_speed(&self) -> Result<(), OsError> {
        Ok(())
    }

    /// Not there yet: a thread's priority takes a system call, or RealtimeKit
    fn raise_to_pro_audio(&self) -> Result<ProAudio, OsError> {
        Err(not_yet("real-time thread priority"))
    }

    fn in_service_session(&self) -> bool {
        unix::in_service_session()
    }

    /// Whether an abort leaves a crash report is up to the distribution. It
    /// does not name `reason`.
    fn before_fatal_end(&self, _reason: &str) {}
}

impl os_api::Radios for LinuxOs {
    /// Not there yet: BlueZ knows them
    fn radios(&self) -> Vec<WindowsRadio> {
        Vec::new()
    }

    /// Not known yet, as [`Self::radios`]
    fn radios_switched_on(&self) -> Option<bool> {
        None
    }
}

/// Not encrypted yet: only the files' permissions keep other users out
impl os_api::Secrets for LinuxOs {
    /// An encrypted file is one of Windows': see [`unix::read_secret`]
    fn read_secret(&self, path: &Path) -> io::Result<Vec<u8>> {
        let data = unix::read_secret(path)?;
        // The keys are of use even where the permissions cannot be changed
        let _ = keep_private(path);
        Ok(data)
    }

    /// A folder that is there already keeps its permissions: it may hold
    /// more than BlueCaster's files
    fn write_secret(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            DirBuilder::new().recursive(true).mode(SECRET_FOLDER).create(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        // One left behind by a crash
        match fs::remove_file(&tmp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        write_private(&tmp, data).and_then(|()| fs::rename(&tmp, path)).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }

    fn unprotect(&self, blob: &[u8]) -> io::Result<Vec<u8>> {
        unix::unprotect(blob)
    }

    /// There is no service, so no scope of its own
    fn use_service_scope(&self) {}

    fn secret_scope(&self) -> Scope {
        Scope::User
    }
}

impl os_api::System for LinuxOs {
    fn windows_version(&self) -> WindowsVersion {
        unix::windows_version()
    }

    /// What this program was built for: Linux runs no other kind by itself
    fn native_machine(&self) -> Option<u16> {
        if cfg!(target_arch = "aarch64") {
            Some(MACHINE_ARM64)
        } else if cfg!(target_arch = "x86_64") {
            Some(MACHINE_X64)
        } else {
            None
        }
    }

    fn reg_key_exists(&self, hive: Hive, key: &str) -> bool {
        unix::reg_key_exists(hive, key)
    }

    fn reg_string(&self, hive: Hive, key: &str, name: &str) -> RegValue<()> {
        unix::reg_string(hive, key, name)
    }

    /// Not listed: the core only looks for older versions, which ran on
    /// Windows alone
    fn running_programs(&self) -> Vec<String> {
        Vec::new()
    }

    fn security_products(&self) -> Result<Vec<SecurityProduct>, String> {
        unix::security_products()
    }

    fn controlled_folder_access(&self) -> RegValue<u32> {
        unix::controlled_folder_access()
    }

    fn memory_integrity(&self) -> RegValue<u32> {
        unix::memory_integrity()
    }
}

/// Not there yet. An error, as an empty answer would say that the PC has no
/// Wi-Fi.
impl os_api::Wifi for LinuxOs {
    fn wifi_survey(&self) -> Result<WifiSurvey, OsError> {
        Err(not_yet("reading the Wi-Fi channels"))
    }

    fn wifi_scan_24ghz(&self, _wait: Duration) -> Result<Vec<AccessPoint>, ScanError> {
        Err(ScanError::Failed(NOT_IMPLEMENTED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_api::{Names as _, Os, Power as _, Process as _, Secrets as _};

    /// A folder of the test's own, not made yet
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bluecaster-linux-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn it_has_every_role() {
        let os: std::sync::Arc<dyn Os> = std::sync::Arc::new(crate::HostOs {});
        assert_eq!(os.secret_scope(), Scope::User);
    }

    #[test]
    fn linux_answers() {
        assert!(LinuxOs.computer_name().is_some());
        assert!(LinuxOs.uptime() > Duration::ZERO);
        assert!(LinuxOs.process_threads().is_some_and(|n| n >= 1));
        assert!(LinuxOs.process_cpu_time().is_some());
    }

    #[test]
    fn the_unit_of_cpu_times() {
        let out = std::process::Command::new("getconf").arg("CLK_TCK").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), linux_text::TICKS_PER_SECOND.to_string());
    }

    #[test]
    fn the_steady_clock_runs_forward() {
        let (at, us) = LinuxOs.steady_moment();
        std::thread::sleep(Duration::from_millis(5));
        let (later_at, later_us) = LinuxOs.steady_moment();
        // The number and the Instant are the same clock
        let passed = u64::try_from((later_at - at).as_micros()).unwrap();
        assert!(passed >= 5_000);
        assert!((later_us - us).abs_diff(passed) <= 1);
    }

    #[test]
    fn a_secret_is_this_users_alone() {
        let root = folder("secrets");
        let file = root.join("pairing").join("keys");
        assert_eq!(LinuxOs.read_secret(&file).unwrap_err().kind(), io::ErrorKind::NotFound);
        LinuxOs.write_secret(&file, b"first").unwrap();
        assert_eq!(LinuxOs.read_secret(&file).unwrap(), b"first");
        assert_eq!((mode(&file), mode(&root.join("pairing")), mode(&root)), (0o600, 0o700, 0o700));
        // Over the old file, with one a crash left behind
        let left = root.join("pairing").join("keys.tmp");
        fs::write(&left, b"half").unwrap();
        LinuxOs.write_secret(&file, b"second").unwrap();
        assert_eq!(LinuxOs.read_secret(&file).unwrap(), b"second");
        assert_eq!(mode(&file), 0o600);
        assert!(!left.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copied_secret_becomes_private() {
        let root = folder("copied");
        fs::create_dir_all(&root).unwrap();
        fs::set_permissions(&root, Permissions::from_mode(0o755)).unwrap();
        let file = root.join("keys");
        fs::write(&file, b"key").unwrap();
        fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
        assert_eq!(LinuxOs.read_secret(&file).unwrap(), b"key");
        assert_eq!(mode(&file), 0o600);
        // The folder was there before and stays as it is
        LinuxOs.write_secret(&file, b"new").unwrap();
        assert_eq!(mode(&root), 0o755);
        let _ = fs::remove_dir_all(&root);
    }

    /// Windows' files cannot be read here, and are left as they are
    #[test]
    fn an_encrypted_secret_stays() {
        let root = folder("encrypted");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("keys");
        let encrypted = [os_api::secrets::MAGIC.as_slice(), b"blob"].concat();
        fs::write(&file, &encrypted).unwrap();
        assert_eq!(LinuxOs.read_secret(&file).unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(fs::read(&file).unwrap(), encrypted);
        let _ = fs::remove_dir_all(&root);
    }
}
