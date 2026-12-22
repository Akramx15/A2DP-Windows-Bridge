//! RFCOMM client channels to a device the stack has a link with: a
//! vendor's control channel (battery, noise control, EQ). Data a channel
//! receives goes to its [`RfcommSink`] on the stack's thread; data to send
//! is queued per channel.

use std::sync::mpsc;
use std::time::Duration;

/// An open channel: its id (unique in this process, also across restarts
/// of the stack) and the largest frame it sends and receives
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RfcommOpened {
    pub id: u32,
    pub mtu: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfcommError {
    /// The stack has no A2DP connection to the device (or is not running)
    NotConnected,
    /// The device's SDP lists no RFCOMM channel for the UUID
    ServiceNotFound,
    /// The stack or the device refused (the stack's status: BTstack's
    /// today)
    Refused(u8),
    /// No open channel with this id (closed, or the stack restarted)
    NoChannel,
    /// Too many channels, the channel's send queue is full, or an open
    /// waited behind others until its deadline
    Busy,
    /// No answer in time: an open ran out of time (its channel is closed if
    /// it opens later); a send or close may still be taken
    NoAnswer,
}

/// Why a channel closed (not for a close of its own client)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RfcommCloseReason {
    /// The device closed it, or the link to the device went down
    Remote,
    /// The A2DP connection to the device ended (the stream was stopped),
    /// together with the link
    Disconnected,
    /// The Bluetooth stack stopped (restart, adapter removed, core exit)
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RfcommEvent {
    Data(Vec<u8>),
    /// The last event of the channel
    Closed(RfcommCloseReason),
}

/// Receives a channel's events with its id, on the stack's thread: it must
/// not block. The first may come before [`crate::Rfcomm::rfcomm_open`]
/// has returned. False after a [`RfcommEvent::Data`]: close the channel
/// (no event follows).
pub type RfcommSink = Box<dyn FnMut(u32, RfcommEvent) -> bool + Send>;

/// The outcome of [`crate::Rfcomm::rfcomm_send`] / `rfcomm_close`, which
/// return before the stack's thread has taken them
pub struct RfcommReply {
    rx: mpsc::Receiver<Result<(), RfcommError>>,
    timeout: Duration,
}

impl RfcommReply {
    /// The stack answers on `rx`; [`RfcommReply::wait`] waits `timeout`
    /// for it
    pub fn new(rx: mpsc::Receiver<Result<(), RfcommError>>, timeout: Duration) -> RfcommReply {
        RfcommReply { rx, timeout }
    }

    pub fn wait(self) -> Result<(), RfcommError> {
        match self.rx.recv_timeout(self.timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => Err(RfcommError::NoAnswer),
            // The stack stopped: its channels are gone
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(RfcommError::NoChannel),
        }
    }
}

/// "0000xxxx-0000-1000-8000-00805F9B34FB"
pub fn uuid_str(u: &[u8; 16]) -> String {
    let h: String = u.iter().map(|b| format!("{b:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Parses a service UUID: 128-bit ("00001101-0000-1000-8000-00805F9B34FB",
/// with or without dashes or braces), or 16 / 32-bit ("1101", "0x1101") on
/// the Bluetooth base UUID. Big endian, as printed.
pub fn parse_uuid(s: &str) -> Option<[u8; 16]> {
    let s = s.trim().trim_start_matches('{').trim_end_matches('}');
    let hex: String = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s).replace('-', "");
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut u = [0u8; 16];
    match hex.len() {
        4 | 8 => {
            u = [0, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0x80, 0x5F, 0x9B, 0x34, 0xFB];
            let short = u32::from_str_radix(&hex, 16).ok()?;
            u[..4].copy_from_slice(&short.to_be_bytes());
        }
        32 => {
            for (i, b) in u.iter_mut().enumerate() {
                *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
            }
        }
        _ => return None,
    }
    Some(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids() {
        let spp = [0, 0, 0x11, 0x01, 0, 0, 0x10, 0, 0x80, 0, 0, 0x80, 0x5F, 0x9B, 0x34, 0xFB];
        assert_eq!(parse_uuid("1101"), Some(spp));
        assert_eq!(parse_uuid("0x1101"), Some(spp));
        assert_eq!(parse_uuid("00001101"), Some(spp));
        assert_eq!(parse_uuid("00001101-0000-1000-8000-00805f9b34fb"), Some(spp));
        assert_eq!(parse_uuid("{00001101-0000-1000-8000-00805F9B34FB}"), Some(spp));
        assert_eq!(parse_uuid("000011010000100080000080 5F9B34FB"), None);
        assert_eq!(parse_uuid("110"), None);
        assert_eq!(parse_uuid("g101"), None);
        assert_eq!(uuid_str(&spp), "00001101-0000-1000-8000-00805F9B34FB");
        let vendor = parse_uuid("0000079a-d102-11e1-9b23-00025b00a5a5").unwrap();
        assert_eq!(uuid_str(&vendor), "0000079A-D102-11E1-9B23-00025B00A5A5");
    }
}
