//! The USB devices of this PC, among them the Bluetooth adapters

use std::time::Duration;

use driver_info::usb::{UsbDevice, UsbNode};

use crate::OsError;

/// The present USB devices. Nothing here changes a device or its driver.
pub trait Adapters: Send + Sync {
    /// All present USB devices (hubs included; filter with
    /// `looks_like_bluetooth` and the chip table). With `probe_winusb`, each
    /// WinUSB-bound device is opened for a moment to read interface 0; one
    /// in use by another program cannot be opened and says so in `probe`.
    fn usb_devices(&self, probe_winusb: bool) -> Result<Vec<UsbDevice>, OsError>;
    /// The Bluetooth address of a WinUSB adapter no program has open
    /// (`device_path`: [`UsbDevice::device_path`]), in the order it is
    /// written. The error starts with "open failed" when another program
    /// has it.
    fn read_bd_addr(&self, device_path: &str, timeout: Duration) -> Result<[u8; 6], String>;
    /// Every present USB device with a VID:PID, with its hub
    fn usb_nodes(&self) -> Vec<UsbNode>;
    /// The power values Windows keeps for the device that decide whether it
    /// may be suspended or wake the PC, by name; empty if they cannot be read
    fn device_power(&self, instance_id: &str) -> Vec<(&'static str, u32)>;
    /// The Bluetooth controllers the system's own driver runs and lets a
    /// program have (Linux); none on a system that lets no program have one
    fn system_controllers(&self) -> Vec<SystemController> {
        Vec::new()
    }
}

/// One of [`Adapters::system_controllers`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemController {
    /// The system's name for it, "hci0"
    pub id: String,
    /// The same adapter's [`UsbDevice::instance_id`] in
    /// [`Adapters::usb_devices`]; None: not a USB one
    pub usb_instance_id: Option<String>,
    /// Turned off by the system's wireless switch (airplane mode)
    pub blocked: bool,
}
