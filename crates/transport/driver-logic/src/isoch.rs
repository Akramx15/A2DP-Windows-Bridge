//! Isochronous streams: what a registered stream's transfers look like,
//! which transfers it takes, and where each packet lies in the buffer.

use driver_proto::check::{self, IsochPipe};
use driver_proto::{IsochPacket, IsochRegister, IsochTransfer};

use crate::status::{self, NtStatus};

/// What is fixed for every transfer of a stream. Valid when zeroed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub pipe: IsochPipe,
    /// IN: packets per transfer; OUT: the most packets of one write
    pub packets: u32,
    /// Bytes per packet (IN: the app's room per packet; OUT: bytes per interval)
    pub packet_len: u32,
    /// Bytes of data of one transfer (OUT: the most)
    pub slot_len: u32,
    pub slots: u32,
}

impl Shape {
    /// ISOCH_REGISTER `request` on `pipe`
    pub fn new(request: &IsochRegister, pipe: IsochPipe) -> Result<Shape, NtStatus> {
        let packet_len = check::isoch_register(request, &pipe).map_err(status::invalid)?;
        let (packets, slot_len) = if pipe.is_in {
            (request.packets, request.packets.checked_mul(packet_len).ok_or(status::INVALID_PARAMETER)?)
        } else {
            let packets = check::isoch_out_packets(request.packet_len, &pipe).ok_or(status::INVALID_PARAMETER)?;
            (packets, request.packet_len)
        };
        Ok(Shape { pipe, packets, packet_len, slot_len, slots: request.slots })
    }

    /// ISOCH_READ (`read`) or ISOCH_WRITE `request` with a data buffer of
    /// `len` bytes: how the transfer goes out
    pub fn transfer(&self, request: &IsochTransfer, read: bool, len: usize) -> Result<Layout, NtStatus> {
        check::isoch_transfer(request.slot, self.slots, request.flags, request.reserved).map_err(status::invalid)?;
        if self.pipe.is_in != read {
            return Err(status::INVALID_PARAMETER);
        }
        if read {
            let (results_len, total) =
                driver_proto::isoch_read_len(self.packets, self.packet_len).ok_or(status::INVALID_PARAMETER)?;
            if len < total {
                return Err(status::BUFFER_TOO_SMALL);
            }
            if len != total {
                return Err(status::INVALID_PARAMETER);
            }
            Ok(Layout { packets: self.packets, stride: self.packet_len, results_len, data_len: self.slot_len })
        } else {
            let data_len = u32::try_from(len).map_err(|_| status::INVALID_PARAMETER)?;
            if data_len > self.slot_len {
                return Err(status::INVALID_PARAMETER);
            }
            // None for an empty write
            let packets = check::isoch_out_packets(data_len, &self.pipe).ok_or(status::INVALID_PARAMETER)?;
            if packets > self.packets {
                return Err(status::INVALID_PARAMETER);
            }
            Ok(Layout { packets, stride: self.pipe.bytes_per_interval, results_len: 0, data_len })
        }
    }
}

/// One transfer: `results_len` bytes of packet results (IN only), then
/// `data_len` bytes of data in `packets` packets
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub packets: u32,
    /// Bytes from one packet's start to the next
    stride: u32,
    pub results_len: usize,
    pub data_len: u32,
}

impl Layout {
    /// Where packet `i` starts in the data. The USB stack takes the length
    /// of an OUT packet from the next offset, so the zero-length packets
    /// that pad a high-speed write all start at the end of the data.
    pub fn offset(&self, i: u32) -> u32 {
        // At most data_len, so it fits
        (u64::from(i) * u64::from(self.stride)).min(u64::from(self.data_len)) as u32
    }
}

/// The length of an isochronous URB: `head` bytes of _URB_ISOCH_TRANSFER
/// and `packets` descriptors of `descriptor` bytes. None: it does not fit
/// the URB's 16-bit length.
pub fn urb_len(head: usize, descriptor: usize, packets: u32) -> Option<u16> {
    let descriptors = usize::try_from(packets).ok()?.checked_mul(descriptor)?;
    u16::try_from(head.checked_add(descriptors)?).ok()
}

/// The result of packet `i` of a read, from its URB descriptor. `length` is
/// never more than the packet's room, whatever the USB stack says.
pub fn packet_result(i: u32, packet_len: u32, length: u32, usbd_status: i32) -> IsochPacket {
    IsochPacket {
        offset: i.saturating_mul(packet_len),
        length: length.min(packet_len),
        status: usbd_status,
        reserved: 0,
    }
}

/// The number of a new stream: the next one after `last` that is not 0 and
/// not `in_use` (by one of the handle's few streams)
pub fn next_stream(last: u32, in_use: impl Fn(u32) -> bool) -> u32 {
    let mut id = last;
    loop {
        id = id.wrapping_add(1).max(1);
        if !in_use(id) {
            return id;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use driver_proto::{ISOCH_CONTINUE, MAX_ISOCH_PACKETS, MAX_ISOCH_SLOT_BYTES};

    use super::*;

    const IN: IsochPipe = IsochPipe { is_in: true, bytes_per_interval: 17, high_speed: false, interval: 1 };
    const OUT: IsochPipe = IsochPipe { is_in: false, ..IN };

    fn sco_in() -> Shape {
        let r = IsochRegister { pipe: 0x83, slots: 8, packets: 3, packet_len: 17, ..Default::default() };
        Shape::new(&r, IN).unwrap()
    }

    fn sco_out(pipe: IsochPipe) -> Shape {
        let r = IsochRegister { pipe: 0x03, slots: 20, packets: 0, packet_len: 258, ..Default::default() };
        Shape::new(&r, pipe).unwrap()
    }

    fn slot(slot: u32) -> IsochTransfer {
        IsochTransfer { stream: 1, slot, flags: ISOCH_CONTINUE, reserved: 0 }
    }

    fn offsets(l: &Layout) -> Vec<u32> {
        (0..l.packets).map(|i| l.offset(i)).collect()
    }

    #[test]
    fn shapes_as_the_sco_path_registers_them() {
        assert_eq!(sco_in(), Shape { pipe: IN, packets: 3, packet_len: 17, slot_len: 51, slots: 8 });
        assert_eq!(sco_out(OUT), Shape { pipe: OUT, packets: 16, packet_len: 17, slot_len: 258, slots: 20 });
        let bad = IsochRegister { pipe: 0x83, slots: 0, packets: 3, packet_len: 17, ..Default::default() };
        assert_eq!(Shape::new(&bad, IN), Err(status::INVALID_PARAMETER));
    }

    #[test]
    fn a_read_needs_exactly_its_results_and_data() {
        let s = sco_in();
        let l = s.transfer(&slot(0), true, 48 + 51).unwrap();
        assert_eq!((l.packets, l.results_len, l.data_len), (3, 48, 51));
        assert_eq!(offsets(&l), [0, 17, 34]);
        assert_eq!(s.transfer(&slot(0), true, 48 + 50), Err(status::BUFFER_TOO_SMALL));
        assert_eq!(s.transfer(&slot(0), true, 0), Err(status::BUFFER_TOO_SMALL));
        assert_eq!(s.transfer(&slot(0), true, 48 + 52), Err(status::INVALID_PARAMETER));
    }

    #[test]
    fn a_full_speed_write_ends_with_a_short_packet() {
        let l = sco_out(OUT).transfer(&slot(19), false, 60).unwrap();
        assert_eq!((l.packets, l.results_len, l.data_len), (4, 0, 60));
        assert_eq!(offsets(&l), [0, 17, 34, 51]);
        // Exactly whole packets: none is empty
        assert_eq!(sco_out(OUT).transfer(&slot(0), false, 34).unwrap().packets, 2);
        assert_eq!(sco_out(OUT).transfer(&slot(0), false, 1).unwrap().packets, 1);
    }

    #[test]
    fn a_high_speed_write_is_padded_at_the_end_of_the_data() {
        let l = sco_out(IsochPipe { high_speed: true, ..OUT }).transfer(&slot(0), false, 60).unwrap();
        assert_eq!(offsets(&l), [0, 17, 34, 51, 60, 60, 60, 60]);
    }

    #[test]
    fn transfers_a_stream_refuses() {
        let (i, o) = (sco_in(), sco_out(OUT));
        // The wrong direction, a missing slot, an unknown flag
        assert_eq!(i.transfer(&slot(0), false, 17), Err(status::INVALID_PARAMETER));
        assert_eq!(o.transfer(&slot(0), true, 99), Err(status::INVALID_PARAMETER));
        assert_eq!(i.transfer(&slot(8), true, 99), Err(status::INVALID_PARAMETER));
        assert_eq!(i.transfer(&IsochTransfer { flags: 2, ..slot(0) }, true, 99), Err(status::INVALID_PARAMETER));
        assert_eq!(i.transfer(&IsochTransfer { reserved: 1, ..slot(0) }, true, 99), Err(status::INVALID_PARAMETER));
        // Empty and longer than the slot
        assert_eq!(o.transfer(&slot(0), false, 0), Err(status::INVALID_PARAMETER));
        assert!(o.transfer(&slot(0), false, 258).is_ok());
        assert_eq!(o.transfer(&slot(0), false, 259), Err(status::INVALID_PARAMETER));
        assert_eq!(o.transfer(&slot(0), false, usize::MAX), Err(status::INVALID_PARAMETER));
    }

    #[test]
    fn packets_never_leave_the_buffer() {
        for high_speed in [false, true] {
            for interval in [1, 2, 3, 4, 16] {
                let s = sco_out(IsochPipe { high_speed, interval, ..OUT });
                for len in 1..=258 {
                    let l = s.transfer(&slot(0), false, len as usize).unwrap();
                    let mut at = offsets(&l);
                    at.push(len);
                    assert_eq!(at[0], 0);
                    // Each packet: 0..=bytes_per_interval bytes, all of len covered
                    assert!(at.windows(2).all(|w| w[0] <= w[1] && w[1] - w[0] <= 17), "{len}: {at:?}");
                    assert!(l.packets <= s.packets);
                }
            }
        }
    }

    #[test]
    fn urb_lengths() {
        assert_eq!(urb_len(128, 12, 3), Some(164));
        // The largest stream still fits the 16-bit length
        assert!(urb_len(256, 12, MAX_ISOCH_PACKETS).is_some());
        assert_eq!(urb_len(128, 12, 6000), None);
        assert_eq!(urb_len(usize::MAX, 12, 1), None);
    }

    #[test]
    fn packet_results_stay_in_their_room() {
        let p = packet_result(2, 17, 17, 0);
        assert_eq!((p.offset, p.length, p.status, p.reserved), (34, 17, 0, 0));
        assert_eq!(packet_result(0, 17, u32::MAX, -5).length, 17);
        assert_eq!(packet_result(0, 17, 0, -5).status, -5);
        // The last packet of the largest slot
        let last = packet_result(255, 1024, 1024, 0);
        assert_eq!(last.offset + last.length, MAX_ISOCH_SLOT_BYTES);
    }

    #[test]
    fn stream_numbers_skip_zero_and_the_ones_in_use() {
        assert_eq!(next_stream(0, |_| false), 1);
        assert_eq!(next_stream(1, |id| id == 2 || id == 3), 4);
        assert_eq!(next_stream(u32::MAX, |_| false), 1);
        assert_eq!(next_stream(u32::MAX - 1, |id| id == u32::MAX || id == 1), 2);
    }
}
