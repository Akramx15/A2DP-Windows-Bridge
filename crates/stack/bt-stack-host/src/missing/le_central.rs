//! LE Audio devices: never ready, as with LE Audio off

use std::time::Duration;

use bt_api::{LeAddr, LeCentral, LeDeviceId, LeScanResult};

use super::WHY;
use crate::StackHost;

/// HCI: Unknown Connection Identifier, the role's "not connected"
const NOT_CONNECTED: u8 = 0x02;

impl LeCentral for StackHost {
    fn le_ready(&self) -> bool {
        false
    }

    fn le_find(&self, _addr: [u8; 6], _timeout: Duration) -> Option<LeScanResult> {
        None
    }

    fn le_find_any(&self, _addrs: &[[u8; 6]], _timeout: Duration) -> Option<(usize, LeScanResult)> {
        None
    }

    fn le_find_any_avoiding(
        &self,
        _addrs: &[[u8; 6]],
        _avoid: &[[u8; 6]],
        _timeout: Duration,
    ) -> Option<(usize, LeScanResult)> {
        None
    }

    fn le_find_any_quietly(&self, _addrs: &[[u8; 6]], _timeout: Duration) -> Option<(usize, LeScanResult)> {
        None
    }

    fn le_watch_returning(
        &self,
        _addrs: &[[u8; 6]],
        _timeout: Duration,
        _stop: &dyn Fn() -> bool,
    ) -> Option<(usize, LeScanResult)> {
        None
    }

    fn le_connect(&self, _addr: LeAddr, _name: &str, _timeout: Duration) -> Result<LeDeviceId, String> {
        Err(WHY.into())
    }

    fn le_connect_within(
        &self,
        _addr: LeAddr,
        _name: &str,
        _link: Duration,
        _timeout: Duration,
    ) -> Result<LeDeviceId, String> {
        Err(WHY.into())
    }

    fn le_connect_bare(&self, _addr: LeAddr, _name: &str, _timeout: Duration) -> Result<LeDeviceId, String> {
        Err(WHY.into())
    }

    fn le_connect_with_keys(&self, _addr: LeAddr, _timeout: Duration) -> Result<LeDeviceId, String> {
        Err(WHY.into())
    }

    fn le_disconnect_all(&self) {}

    fn le_cancelled(&self) -> bool {
        self.canceller.is_cancelled()
    }

    fn le_set_link_interval(&self, _device: LeDeviceId, _interval: u16, _timeout: u16) -> Result<(), u8> {
        Err(NOT_CONNECTED)
    }

    fn le_down_reason(&self, _device: LeDeviceId) -> Option<u8> {
        None
    }

    fn le_link_interval(&self, _device: LeDeviceId) -> Option<u16> {
        None
    }

    fn le_known_sets(&self) -> Vec<(u32, Vec<[u8; 6]>)> {
        Vec::new()
    }

    fn le_remote_volume(&self) -> Option<u8> {
        None
    }

    fn le_request_volume(&self, _level: u8) -> bool {
        false
    }
}
