//! The shared radio where it does not exist: it hands an adapter to Windows
//! over USB/IP, so on another OS opening it fails with a clear error.

use bt_hci::{HciBackend, Upstream};

use super::status::{SharedRadioHook, SharedRadioState, SharedRadioStatus};
use crate::usb_link::LinkMethod;

const NOT_SUPPORTED: &str = "the shared radio is not supported on this system (Windows only)";

/// Takes what the Windows one takes, and never opens
pub struct SharedRadio {
    on_status: Option<SharedRadioHook>,
}

impl SharedRadio {
    pub fn new(_adapter: &str, _peers: &[String], on_status: Option<SharedRadioHook>) -> Self {
        Self { on_status }
    }

    #[cfg(debug_assertions)]
    pub fn emulated(_share: &crate::source::EmulatedShare, on_status: Option<SharedRadioHook>) -> Self {
        Self { on_status }
    }

    pub fn with_mediatek(self, _ids: Vec<(u16, u16)>) -> Self {
        self
    }

    pub fn with_link(self, _link: LinkMethod) -> Self {
        self
    }
}

impl HciBackend for SharedRadio {
    fn is_async(&self) -> bool {
        false
    }

    /// The adapter is opened without its isochronous interface
    fn carries_sco(&self) -> bool {
        false
    }

    fn open(&mut self, _upstream: Upstream) -> Result<(), String> {
        tracing::warn!(target: "shared_radio", "{NOT_SUPPORTED}");
        if let Some(hook) = &self.on_status {
            hook(&SharedRadioStatus::new(SharedRadioState::Stopped, Some(NOT_SUPPORTED.into())));
        }
        Err(NOT_SUPPORTED.into())
    }

    fn close(&mut self) {}

    fn send(&mut self, _packet_type: u8, _packet: &[u8]) -> bool {
        false
    }
}
