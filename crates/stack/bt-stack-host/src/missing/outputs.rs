//! More headphones beside the stream's: they do not connect, the stream
//! plays on

use bt_api::{ConfigureError, ConnectFailure, OutputLink, OutputStream, Outputs, SetConfiguration};

use super::WHY;
use crate::StackHost;

impl Outputs for StackHost {
    fn output_connect(&self, _addr: [u8; 6], _control: bool) -> Result<OutputStream, ConnectFailure> {
        tracing::warn!("another headphone: {WHY}");
        Err(ConnectFailure::Other)
    }

    fn output_configure(&self, _slot: usize, _config: &SetConfiguration) -> Result<u16, ConfigureError> {
        Err(ConfigureError::NotConnected)
    }

    fn output_start(&self, _slot: usize) -> bool {
        false
    }

    fn output_set_volume(&self, _slot: usize, _volume: u8) {}

    fn output_link(&self, _slot: usize) -> OutputLink {
        OutputLink::default()
    }

    fn output_close(&self, _slot: usize) {}
}
