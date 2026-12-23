//! Looking for devices: nothing is found, at once. A device is connected by
//! the address the profile has.

use bt_api::{DiscoveredDevice, Discovery, NearbyLe};

use super::{WHY, missing};
use crate::StackHost;

impl Discovery for StackHost {
    fn scan(&self, seconds: u32) -> Vec<DiscoveredDevice> {
        self.scan_with(seconds, &mut |_| {})
    }

    fn scan_with(&self, _seconds: u32, _on_found: &mut dyn FnMut(&[DiscoveredDevice])) -> Vec<DiscoveredDevice> {
        // The user waits for a list
        tracing::warn!("looking for devices: {WHY}");
        Vec::new()
    }

    fn stop_scan(&self) {}

    fn scan_stopped(&self) -> bool {
        false
    }

    fn le_survey(&self, _seconds: u32) -> Option<Vec<NearbyLe>> {
        Some(Vec::new())
    }

    fn remote_name(&self, _addr: [u8; 6]) -> Option<String> {
        missing("name of a device");
        None
    }
}
