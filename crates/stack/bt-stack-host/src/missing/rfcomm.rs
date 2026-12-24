//! RFCOMM: as if the device had no such service. A maker's control protocol
//! is given up on that; "not connected" would be tried again.

use std::sync::mpsc;
use std::time::Duration;

use bt_api::{Rfcomm, RfcommError, RfcommOpened, RfcommReply, RfcommSink};

use super::missing;
use crate::StackHost;

fn no_channel() -> RfcommReply {
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = tx.send(Err(RfcommError::NoChannel));
    RfcommReply::new(rx, Duration::ZERO)
}

impl Rfcomm for StackHost {
    fn rfcomm_open(&self, _addr: [u8; 6], _uuid: [u8; 16], _sink: RfcommSink) -> Result<RfcommOpened, RfcommError> {
        missing("RFCOMM channel");
        Err(RfcommError::ServiceNotFound)
    }

    fn rfcomm_open_channel(
        &self,
        _addr: [u8; 6],
        _channel: u8,
        _sink: RfcommSink,
    ) -> Result<RfcommOpened, RfcommError> {
        missing("RFCOMM channel");
        Err(RfcommError::ServiceNotFound)
    }

    fn rfcomm_send(&self, _id: u32, _data: Vec<u8>) -> RfcommReply {
        no_channel()
    }

    fn rfcomm_close(&self, _id: u32) -> RfcommReply {
        no_channel()
    }
}
