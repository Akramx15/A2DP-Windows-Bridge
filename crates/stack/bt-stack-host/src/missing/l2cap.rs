//! L2CAP channels of a maker's own: as without a connection to the device

use std::sync::mpsc;
use std::time::Duration;

use bt_api::{L2cap, L2capAccept, L2capError, L2capOpened, L2capReply, L2capSink};

use super::missing;
use crate::StackHost;

fn no_channel() -> L2capReply {
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = tx.send(Err(L2capError::NoChannel));
    L2capReply::new(rx, Duration::ZERO)
}

impl L2cap for StackHost {
    fn l2cap_listen(&self, _addr: [u8; 6], _psm: u16, _accept: L2capAccept) -> Result<u32, L2capError> {
        missing("L2CAP listener");
        Err(L2capError::NotConnected)
    }

    fn l2cap_unlisten(&self, _id: u32) -> L2capReply {
        no_channel()
    }

    fn l2cap_open(&self, _addr: [u8; 6], _psm: u16, _sink: L2capSink) -> Result<L2capOpened, L2capError> {
        missing("L2CAP channel");
        Err(L2capError::NotConnected)
    }

    fn l2cap_send(&self, _id: u32, _data: Vec<u8>) -> L2capReply {
        no_channel()
    }

    fn l2cap_close(&self, _id: u32) -> L2capReply {
        no_channel()
    }
}
