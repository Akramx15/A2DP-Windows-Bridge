//! The link to adapters on BlueCaster's own driver. Not available yet: an
//! open fails with [`crate::usb::OpenFailure::LinkUnavailable`]. The types
//! below cannot be made, so nothing past `available` ever runs.

use std::task::{Context, Poll};
use std::time::Duration;

use nusb::Speed;
use nusb::descriptors::{ConfigurationDescriptor, DeviceDescriptor, InterfaceDescriptor};
use nusb::transfer::{Buffer, Completion, ControlIn, ControlOut, TransferError};

use super::{
    FoundDevice, IsochInStream, IsochOutStream, LinkDevice, LinkError, LinkInterface, LinkMethod, LinkPipe, PipeInfo,
    UsbLink, WaitHandle, Win32Error,
};
use crate::usb::UsbCandidate;

/// Adapters on BlueCaster's own driver
#[derive(Debug, Clone, Copy, Default)]
pub struct DriverLink;

/// What the driver link would open; none exists yet
#[derive(Debug, Clone, Copy)]
pub enum Unavailable {}

impl UsbLink for DriverLink {
    type Token = Unavailable;
    type Device = Unavailable;

    fn method(&self) -> LinkMethod {
        LinkMethod::Driver
    }

    fn driver_name(&self) -> &'static str {
        "BlueCaster driver"
    }

    fn available(&self) -> Result<(), String> {
        Err("the BlueCaster driver link is not available in this version".into())
    }

    fn accepts(&self, _: &UsbCandidate) -> bool {
        false
    }

    fn list(&self) -> Result<Vec<FoundDevice<Unavailable>>, String> {
        Ok(Vec::new())
    }

    fn open(&self, device: &FoundDevice<Unavailable>) -> Result<Unavailable, LinkError> {
        match device.token {}
    }
}

impl LinkDevice for Unavailable {
    type Interface = Unavailable;

    fn device_descriptor(&self) -> DeviceDescriptor {
        match *self {}
    }

    fn speed(&self) -> Option<Speed> {
        match *self {}
    }

    fn active_configuration(&self) -> Result<ConfigurationDescriptor<'_>, String> {
        match *self {}
    }

    fn configurations(&self) -> Vec<ConfigurationDescriptor<'_>> {
        match *self {}
    }

    fn claim_interface(&self, _: u8) -> Result<Unavailable, LinkError> {
        match *self {}
    }
}

impl LinkInterface for Unavailable {
    type InterruptIn = Unavailable;
    type InterruptOut = Unavailable;
    type BulkIn = Unavailable;
    type BulkOut = Unavailable;
    type IsochIn = Unavailable;
    type IsochOut = Unavailable;

    fn descriptors(&self) -> Vec<InterfaceDescriptor<'_>> {
        match *self {}
    }

    fn alt_setting(&self) -> u8 {
        match *self {}
    }

    fn set_alt_setting(&self, _: u8) -> Result<(), LinkError> {
        match *self {}
    }

    fn interrupt_in(&self, _: u8) -> Result<Unavailable, LinkError> {
        match *self {}
    }

    fn interrupt_out(&self, _: u8) -> Result<Unavailable, LinkError> {
        match *self {}
    }

    fn bulk_in(&self, _: u8) -> Result<Unavailable, LinkError> {
        match *self {}
    }

    fn bulk_out(&self, _: u8) -> Result<Unavailable, LinkError> {
        match *self {}
    }

    fn control_in(&self, _: ControlIn, _: Duration) -> Result<Vec<u8>, TransferError> {
        match *self {}
    }

    fn control_out(&self, _: ControlOut<'_>, _: Duration) -> Result<(), TransferError> {
        match *self {}
    }

    fn control_out_raw(&self, _: [u8; 8], _: &[u8], _: Duration) -> Result<u32, Win32Error> {
        match *self {}
    }

    fn isoch_pipes(&self, _: u8) -> Result<Vec<PipeInfo>, Win32Error> {
        match *self {}
    }

    fn isoch_in(&self, _: u8, _: usize, _: usize, _: usize) -> Result<Unavailable, Win32Error> {
        match *self {}
    }

    fn isoch_out(&self, _: u8, _: usize, _: usize) -> Result<Unavailable, Win32Error> {
        match *self {}
    }
}

impl LinkPipe for Unavailable {
    fn address(&self) -> u8 {
        match *self {}
    }

    fn max_packet_size(&self) -> usize {
        match *self {}
    }

    fn pending(&self) -> usize {
        match *self {}
    }

    fn submit(&mut self, _: Buffer) {
        match *self {}
    }

    fn cancel_all(&mut self) {
        match *self {}
    }

    fn wait_next_complete(&mut self, _: Duration) -> Option<Completion> {
        match *self {}
    }

    fn poll_next_complete(&mut self, _: &mut Context<'_>) -> Poll<Completion> {
        match *self {}
    }

    fn clear_halt(&mut self) -> Result<(), LinkError> {
        match *self {}
    }
}

impl IsochInStream for Unavailable {
    fn transfers(&self) -> usize {
        match *self {}
    }

    fn submit(&mut self, _: usize, _: bool) -> Result<(), Win32Error> {
        match *self {}
    }

    fn wait_handle(&self, _: usize) -> WaitHandle<'_> {
        match *self {}
    }

    fn complete(&mut self, _: usize) -> Option<Result<(), Win32Error>> {
        match *self {}
    }

    fn packets(&self, _: usize) -> Vec<Result<&[u8], i32>> {
        match *self {}
    }

    fn abort(&mut self) -> bool {
        match *self {}
    }
}

impl IsochOutStream for Unavailable {
    fn slots(&self) -> usize {
        match *self {}
    }

    fn submit(&mut self, _: usize, _: &[u8], _: bool) -> Result<(), Win32Error> {
        match *self {}
    }

    fn wait_handle(&self, _: usize) -> WaitHandle<'_> {
        match *self {}
    }

    fn complete(&mut self, _: usize) -> Option<Result<u32, Win32Error>> {
        match *self {}
    }

    fn abort(&mut self) -> bool {
        match *self {}
    }
}
