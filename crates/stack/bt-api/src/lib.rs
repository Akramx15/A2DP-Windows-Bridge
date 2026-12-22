//! What code above the Bluetooth stack programs against, whichever stack
//! runs: the data types of its calls, today those of vendor-control (the
//! headphone makers' control protocols).
//!
//! - [`rfcomm`]: RFCOMM client channels and service UUIDs
//! - [`l2cap`]: classic L2CAP channels on a PSM
//! - [`le`]: LE addresses, scan results, GATT services, LE keys
//! - [`sdp`]: SDP records and the Device ID
//!
//! bt-host (BTstack today) uses these types in its own calls and re-exports
//! them at their old paths, so the core compiles unchanged. The goal is an
//! own stack in place of BTstack: whatever programs against this crate
//! keeps working then. So nothing specific to one stack may be added here:
//! no BTstack types, constants or callbacks, no dependency on btstack-sys
//! or bt-host, and no unsafe code. A status a stack gives back stays a
//! plain number (an ATT error code, or the stack's own status: BTstack's
//! today).

#![forbid(unsafe_code)]

pub mod l2cap;
pub mod le;
pub mod rfcomm;
pub mod sdp;

pub use bt_hci::{addr_str, parse_addr};
pub use l2cap::{L2capAccept, L2capCloseReason, L2capError, L2capEvent, L2capOpened, L2capReply, L2capSink};
pub use le::{
    HearingAidAdvert, LE_NO_ANSWER, LeAddr, LeAdvertType, LeDeviceId, LeDeviceInfo, LeGattChar, LeGattService, LeKeys,
    LeScanResult,
};
pub use rfcomm::{
    RfcommCloseReason, RfcommError, RfcommEvent, RfcommOpened, RfcommReply, RfcommSink, parse_uuid, uuid_str,
};
pub use sdp::{DeviceId, ID_SOURCE_BLUETOOTH, ID_SOURCE_USB, SdpRecord, ServicesError, device_id};
