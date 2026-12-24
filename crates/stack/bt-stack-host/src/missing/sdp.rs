//! A device's list of services. The engine asks for the A2DP record alone.

use bt_api::{Sdp, SdpRecord, ServicesError};

use super::missing;
use crate::StackHost;

/// HCI: Unsupported Feature or Parameter Value
const UNSUPPORTED: u8 = 0x11;

impl Sdp for StackHost {
    fn device_services(&self, _addr: [u8; 6]) -> Result<Vec<SdpRecord>, ServicesError> {
        missing("services of a device");
        Err(ServicesError::Failed(UNSUPPORTED))
    }
}
