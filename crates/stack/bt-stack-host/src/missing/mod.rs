//! The roles this stack does not have yet, one file each. Every answer is one
//! the core already takes from bt-host on an adapter or a device without the
//! feature: it goes on without, and does not ask again in a loop. Nothing
//! here waits.
//!
//! A role that is written leaves this folder: its file goes, and one beside
//! `stream.rs` takes its place.

mod asha;
mod auracast;
mod avrcp;
mod discovery;
mod gatt;
mod hid;
mod l2cap;
mod le_central;
mod le_unicast;
mod outputs;
mod rfcomm;
mod sdp;
mod sink;
mod voice;

/// Why, where a call can say it
const WHY: &str = "not supported by this Bluetooth stack yet";

/// For the log, where the answer alone does not tell
fn missing(what: &str) {
    tracing::debug!("{what}: {WHY}");
}
