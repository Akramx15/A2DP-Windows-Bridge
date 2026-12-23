//! LE devices: never ready, so none is looked for. The calls answer as for
//! a device that is gone.

use std::sync::mpsc;
use std::time::Duration;

use bt_api::{GattClient, LE_NO_ANSWER, LeAddr, LeDeviceId, LeDeviceInfo, LeGattService, LeScanResult};

use super::WHY;
use crate::StackHost;

impl GattClient for StackHost {
    fn gatt_ready(&self) -> bool {
        false
    }

    fn le_radio_taken(&self) -> bool {
        false
    }

    fn le_scan(&self, _duration: Duration) -> Vec<LeScanResult> {
        Vec::new()
    }

    fn le_scan_start(&self) -> bool {
        false
    }

    fn le_scan_start_quietly(&self) -> bool {
        false
    }

    fn le_scan_results(&self) -> Vec<LeScanResult> {
        Vec::new()
    }

    fn le_scan_stop(&self) -> Vec<LeScanResult> {
        Vec::new()
    }

    fn le_devices(&self) -> Vec<LeDeviceInfo> {
        Vec::new()
    }

    fn le_connect_unsecured(&self, _addr: LeAddr, _name: &str, _timeout: Duration) -> Result<LeDeviceId, String> {
        Err(WHY.into())
    }

    fn le_connected(&self, _device: LeDeviceId) -> bool {
        false
    }

    fn le_disconnect(&self, _device: LeDeviceId) {}

    fn le_services(&self, _device: LeDeviceId) -> Vec<LeGattService> {
        Vec::new()
    }

    fn le_write(&self, _device: LeDeviceId, _value_handle: u16, _value: Vec<u8>) -> Result<(), u8> {
        Err(LE_NO_ANSWER)
    }

    fn le_write_command(&self, _device: LeDeviceId, _value_handle: u16, _value: Vec<u8>) -> Result<(), u8> {
        Err(LE_NO_ANSWER)
    }

    fn le_watch(&self, _device: LeDeviceId, _value_handle: u16) -> Result<mpsc::Receiver<Vec<u8>>, u8> {
        Err(LE_NO_ANSWER)
    }

    fn le_watch_any(&self, _device: LeDeviceId, _value_handle: u16) -> Result<mpsc::Receiver<Vec<u8>>, u8> {
        Err(LE_NO_ANSWER)
    }

    fn le_read(&self, _device: LeDeviceId, _value_handle: u16) -> Result<Vec<u8>, u8> {
        Err(LE_NO_ANSWER)
    }
}
