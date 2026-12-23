//! BlueCaster's own Bluetooth host stack, as state machines without I/O:
//! packets, commands and the time go in, packets and events come out. No
//! threads and no clock, so every sequence can be tested. The runtime
//! (bt-stack) drives it; the PDUs are bt-proto's.
//!
//! From below to above:
//! - `hci`: bring-up, commands and their flow control
//! - `acl`: data cut into packets, the controller's buffers
//! - `link`: ACL links, pairing, encryption, roles
//! - `l2cap`: channels; every protocol is a client of it
//! - `sdp`, `avdtp`: the protocols, `a2dp`: the order of a connection
//! - [`Engine`]: puts them together
//!
//! Each module has a queue of outputs its owner drains; none calls another
//! behind the engine's back. A further protocol is a new
//! [`l2cap::Client`] with its module, a further kind of link a module next
//! to `link`.

#![forbid(unsafe_code)]

pub mod a2dp;
pub mod acl;
pub mod avdtp;
mod engine;
pub mod hci;
pub mod l2cap;
pub mod link;
pub mod sdp;

pub use bt_proto::hci::Role;
pub use engine::{Config, Engine, Event};

/// The time since some start, the same for all calls
pub type Time = std::time::Duration;
