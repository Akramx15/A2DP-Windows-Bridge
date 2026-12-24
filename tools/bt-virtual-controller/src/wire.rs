//! Reads the parameters of a command and builds packets for the host.

use crate::BdAddr;

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(taken)
    }

    pub fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.bytes(N)?.try_into().ok()
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.array().map(|[b]| b)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    /// Three bytes: a class of device, an inquiry access code
    pub fn u24(&mut self) -> Option<u32> {
        self.array().map(|[a, b, c]| u32::from_le_bytes([a, b, c, 0]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub fn addr(&mut self) -> Option<BdAddr> {
        self.array().map(BdAddr::from_wire)
    }

    /// A connection handle: the upper four bits mean nothing
    pub fn handle(&mut self) -> Option<u16> {
        self.u16().map(|h| h & 0x0FFF)
    }
}

/// Parameters, written field by field
#[derive(Default)]
pub struct Params(pub Vec<u8>);

impl Params {
    pub fn new() -> Params {
        Params::default()
    }

    pub fn u8(mut self, v: u8) -> Params {
        self.0.push(v);
        self
    }

    pub fn u16(self, v: u16) -> Params {
        self.bytes(&v.to_le_bytes())
    }

    pub fn u24(self, v: u32) -> Params {
        self.bytes(&v.to_le_bytes()[..3])
    }

    pub fn u32(self, v: u32) -> Params {
        self.bytes(&v.to_le_bytes())
    }

    pub fn addr(self, v: BdAddr) -> Params {
        self.bytes(&v.to_wire())
    }

    pub fn bytes(mut self, v: &[u8]) -> Params {
        self.0.extend_from_slice(v);
        self
    }

    /// `v` cut or filled with zeros to `n` bytes
    pub fn padded(mut self, v: &[u8], n: usize) -> Params {
        let end = self.0.len() + n;
        self.0.extend_from_slice(&v[..v.len().min(n)]);
        self.0.resize(end, 0);
        self
    }
}
