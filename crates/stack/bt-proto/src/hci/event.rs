//! HCI events (Core Vol 4 Part E, 7.7)

use super::{HANDLE_MASK, Role};
use crate::wire::Reader;
use crate::{BdAddr, ParseError};

/// What a connection carries
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkType {
    Sco,
    Acl,
    Esco,
    Other(u8),
}

impl LinkType {
    fn from_wire(v: u8) -> LinkType {
        match v {
            0 => LinkType::Sco,
            1 => LinkType::Acl,
            2 => LinkType::Esco,
            v => LinkType::Other(v),
        }
    }
}

/// An event from the controller. Keys and addresses are left out of `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    ConnectionComplete {
        status: u8,
        handle: u16,
        addr: BdAddr,
        link_type: LinkType,
    },
    ConnectionRequest {
        addr: BdAddr,
        class: u32,
        link_type: LinkType,
    },
    DisconnectionComplete {
        status: u8,
        handle: u16,
        reason: u8,
    },
    AuthenticationComplete {
        status: u8,
        handle: u16,
    },
    EncryptionChange {
        status: u8,
        handle: u16,
        on: bool,
        /// In bytes; only version 2 of the event tells it
        key_size: Option<u8>,
    },
    CommandComplete {
        credits: u8,
        opcode: u16,
        params: Vec<u8>,
    },
    CommandStatus {
        status: u8,
        credits: u8,
        opcode: u16,
    },
    HardwareError {
        code: u8,
    },
    FlushOccurred {
        handle: u16,
    },
    RoleChange {
        status: u8,
        addr: BdAddr,
        role: Role,
    },
    /// (handle, packets) for each link
    NumberOfCompletedPackets {
        completed: Vec<(u16, u16)>,
    },
    PinCodeRequest {
        addr: BdAddr,
    },
    LinkKeyRequest {
        addr: BdAddr,
    },
    LinkKeyNotification {
        addr: BdAddr,
        key: [u8; 16],
        key_type: u8,
    },
    IoCapabilityRequest {
        addr: BdAddr,
    },
    UserConfirmationRequest {
        addr: BdAddr,
    },
    UserPasskeyRequest {
        addr: BdAddr,
    },
    RemoteOobDataRequest {
        addr: BdAddr,
    },
    SimplePairingComplete {
        status: u8,
        addr: BdAddr,
    },
    /// An event not read here
    Other {
        code: u8,
    },
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::ConnectionComplete { status, handle, .. } => {
                write!(f, "ConnectionComplete(status 0x{status:02X}, handle 0x{handle:04X})")
            }
            Event::DisconnectionComplete { handle, reason, .. } => {
                write!(f, "DisconnectionComplete(handle 0x{handle:04X}, reason 0x{reason:02X})")
            }
            Event::AuthenticationComplete { status, handle } => {
                write!(f, "AuthenticationComplete(status 0x{status:02X}, handle 0x{handle:04X})")
            }
            Event::EncryptionChange { status, handle, on, .. } => {
                write!(f, "EncryptionChange(status 0x{status:02X}, handle 0x{handle:04X}, on {on})")
            }
            Event::CommandComplete { opcode, .. } => write!(f, "CommandComplete(0x{opcode:04X})"),
            Event::CommandStatus { status, opcode, .. } => {
                write!(f, "CommandStatus(0x{opcode:04X}, status 0x{status:02X})")
            }
            Event::Other { code } => write!(f, "Other(0x{code:02X})"),
            Event::ConnectionRequest { .. } => f.write_str("ConnectionRequest"),
            Event::HardwareError { code } => write!(f, "HardwareError(0x{code:02X})"),
            Event::FlushOccurred { handle } => write!(f, "FlushOccurred(handle 0x{handle:04X})"),
            Event::RoleChange { status, role, .. } => write!(f, "RoleChange(status 0x{status:02X}, {role:?})"),
            Event::NumberOfCompletedPackets { completed } => write!(f, "NumberOfCompletedPackets({completed:?})"),
            Event::PinCodeRequest { .. } => f.write_str("PinCodeRequest"),
            Event::LinkKeyRequest { .. } => f.write_str("LinkKeyRequest"),
            Event::LinkKeyNotification { key_type, .. } => write!(f, "LinkKeyNotification(type {key_type})"),
            Event::IoCapabilityRequest { .. } => f.write_str("IoCapabilityRequest"),
            Event::UserConfirmationRequest { .. } => f.write_str("UserConfirmationRequest"),
            Event::UserPasskeyRequest { .. } => f.write_str("UserPasskeyRequest"),
            Event::RemoteOobDataRequest { .. } => f.write_str("RemoteOobDataRequest"),
            Event::SimplePairingComplete { status, .. } => write!(f, "SimplePairingComplete(status 0x{status:02X})"),
        }
    }
}

impl Event {
    /// Reads a whole event packet (code, length, parameters)
    pub fn parse(packet: &[u8]) -> Result<Event, ParseError> {
        let mut r = Reader::new(packet);
        let code = r.u8()?;
        let len = r.u8()?;
        let mut p = Reader::new(r.take(len.into())?);
        let handle = |p: &mut Reader| p.u16_le().map(|h| h & HANDLE_MASK);
        Ok(match code {
            0x03 => Event::ConnectionComplete {
                status: p.u8()?,
                handle: handle(&mut p)?,
                addr: p.addr()?,
                link_type: LinkType::from_wire(p.u8()?),
            },
            0x04 => Event::ConnectionRequest {
                addr: p.addr()?,
                class: {
                    let [a, b, c] = p.array()?;
                    u32::from_le_bytes([a, b, c, 0])
                },
                link_type: LinkType::from_wire(p.u8()?),
            },
            0x05 => Event::DisconnectionComplete { status: p.u8()?, handle: handle(&mut p)?, reason: p.u8()? },
            0x06 => Event::AuthenticationComplete { status: p.u8()?, handle: handle(&mut p)? },
            0x08 | 0x59 => Event::EncryptionChange {
                status: p.u8()?,
                handle: handle(&mut p)?,
                on: p.u8()? != 0,
                key_size: if code == 0x59 { Some(p.u8()?) } else { None },
            },
            0x0E => Event::CommandComplete { credits: p.u8()?, opcode: p.u16_le()?, params: p.rest().to_vec() },
            0x0F => Event::CommandStatus { status: p.u8()?, credits: p.u8()?, opcode: p.u16_le()? },
            0x10 => Event::HardwareError { code: p.u8()? },
            0x11 => Event::FlushOccurred { handle: handle(&mut p)? },
            0x12 => Event::RoleChange { status: p.u8()?, addr: p.addr()?, role: Role::from_wire(p.u8()?) },
            0x13 => {
                let n = p.u8()?;
                let mut completed = Vec::with_capacity(n.into());
                for _ in 0..n {
                    completed.push((handle(&mut p)?, p.u16_le()?));
                }
                Event::NumberOfCompletedPackets { completed }
            }
            0x16 => Event::PinCodeRequest { addr: p.addr()? },
            0x17 => Event::LinkKeyRequest { addr: p.addr()? },
            0x18 => Event::LinkKeyNotification { addr: p.addr()?, key: p.array()?, key_type: p.u8()? },
            0x31 => Event::IoCapabilityRequest { addr: p.addr()? },
            0x33 => Event::UserConfirmationRequest { addr: p.addr()? },
            0x34 => Event::UserPasskeyRequest { addr: p.addr()? },
            0x35 => Event::RemoteOobDataRequest { addr: p.addr()? },
            0x36 => Event::SimplePairingComplete { status: p.u8()?, addr: p.addr()? },
            code => Event::Other { code },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDR: BdAddr = BdAddr([0x00, 0xA2, 0xD0, 0x00, 0x00, 0x02]);

    #[test]
    fn connection_events() {
        assert_eq!(
            Event::parse(&[0x03, 11, 0, 0x01, 0x00, 0x02, 0, 0, 0xD0, 0xA2, 0, 1, 0]).unwrap(),
            Event::ConnectionComplete { status: 0, handle: 1, addr: ADDR, link_type: LinkType::Acl }
        );
        assert_eq!(
            Event::parse(&[0x04, 10, 0x02, 0, 0, 0xD0, 0xA2, 0, 0x04, 0x04, 0x24, 1]).unwrap(),
            Event::ConnectionRequest { addr: ADDR, class: 0x240404, link_type: LinkType::Acl }
        );
        assert_eq!(
            Event::parse(&[0x05, 4, 0, 0x01, 0x00, 0x13]).unwrap(),
            Event::DisconnectionComplete { status: 0, handle: 1, reason: 0x13 }
        );
        assert_eq!(
            Event::parse(&[0x12, 8, 0, 0x02, 0, 0, 0xD0, 0xA2, 0, 1]).unwrap(),
            Event::RoleChange { status: 0, addr: ADDR, role: Role::Peripheral }
        );
    }

    #[test]
    fn command_answers_and_credits() {
        assert_eq!(
            Event::parse(&[0x0E, 4, 1, 0x03, 0x0C, 0]).unwrap(),
            Event::CommandComplete { credits: 1, opcode: 0x0C03, params: vec![0] }
        );
        assert_eq!(
            Event::parse(&[0x0F, 4, 0x0C, 2, 0x05, 0x04]).unwrap(),
            Event::CommandStatus { status: 0x0C, credits: 2, opcode: 0x0405 }
        );
        assert_eq!(
            Event::parse(&[0x13, 9, 2, 1, 0, 3, 0, 2, 0, 1, 0]).unwrap(),
            Event::NumberOfCompletedPackets { completed: vec![(1, 3), (2, 1)] }
        );
    }

    #[test]
    fn both_encryption_change_versions() {
        let on = |key_size| Event::EncryptionChange { status: 0, handle: 1, on: true, key_size };
        assert_eq!(Event::parse(&[0x08, 4, 0, 1, 0, 1]).unwrap(), on(None));
        assert_eq!(Event::parse(&[0x59, 5, 0, 1, 0, 2, 16]).unwrap(), on(Some(16)));
    }

    #[test]
    fn a_key_is_not_in_debug_output() {
        let mut p = vec![0x18, 23, 0x02, 0, 0, 0xD0, 0xA2, 0];
        p.extend_from_slice(&[0x5A; 16]);
        p.push(4);
        let e = Event::parse(&p).unwrap();
        assert_eq!(e, Event::LinkKeyNotification { addr: ADDR, key: [0x5A; 16], key_type: 4 });
        assert_eq!(format!("{e:?}"), "LinkKeyNotification(type 4)");
    }

    #[test]
    fn every_event_cut_short_is_an_error_not_a_panic() {
        for code in 0..=0xFFu8 {
            for len in 0..40usize {
                let mut p = vec![code, len as u8];
                p.resize(2 + len, 0xFF);
                let _ = Event::parse(&p);
                p.truncate(1 + len);
                if len > 0 {
                    assert_eq!(Event::parse(&p), Err(ParseError::Truncated));
                }
            }
        }
    }
}
