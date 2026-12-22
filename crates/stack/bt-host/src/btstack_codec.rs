//! BTstack's A2DP codec events as raw codec information (BTstack only).
//!
//! The stack hands every codec up as its raw codec information
//! ([`bt_api::RawSep`]). BTstack reports a vendor codec's capability so,
//! but parses SBC's and AAC's into fields first: their codec information
//! elements are rebuilt here (A2DP 4.3.2 and 4.5.2), bit for bit as the
//! device sent them. Other codec types BTstack parses (MPEG-1,2 Audio,
//! ATRAC, MPEG-D USAC) are not handed up, as before.
//!
//! This is the only place in the stack that knows a codec's layout, and
//! only because BTstack takes it apart. An own stack hands the bytes up as
//! they come.

use bt_api::RawSep;
use btstack_sys::consts::*;

use crate::events::{le16, le24, subevent, u8_at};

/// AVDTP media codec types of the codecs BTstack parses itself
pub(crate) const CODEC_TYPE_SBC: u8 = 0x00;
pub(crate) const CODEC_TYPE_AAC: u8 = 0x02;

/// The fields of BTstack's SBC capability event
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct SbcFields {
    pub sampling_frequency: u8,
    pub channel_mode: u8,
    pub block_length: u8,
    pub subbands: u8,
    pub allocation_method: u8,
    pub min_bitpool: u8,
    pub max_bitpool: u8,
}

impl SbcFields {
    /// The SBC codec information BTstack split into these fields
    pub fn info(&self) -> Vec<u8> {
        vec![
            (self.sampling_frequency << 4) | (self.channel_mode & 0x0F),
            (self.block_length << 4) | ((self.subbands & 0x03) << 2) | (self.allocation_method & 0x03),
            self.min_bitpool,
            self.max_bitpool,
        ]
    }
}

/// The fields of BTstack's AAC capability event
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct AacFields {
    pub object_types: u8,
    pub sampling_frequency: u16,
    pub channels: u8,
    pub bit_rate: u32,
    pub vbr: bool,
    pub drc: bool,
}

impl AacFields {
    /// The AAC codec information BTstack split into these fields
    pub fn info(&self) -> Vec<u8> {
        let freq = self.sampling_frequency & 0x0FFF;
        let rate = self.bit_rate & 0x7F_FFFF;
        vec![
            (self.object_types << 1) | u8::from(self.drc),
            (freq >> 4) as u8,
            (((freq & 0x0F) as u8) << 4) | (self.channels & 0x0F),
            (u8::from(self.vbr) << 7) | (rate >> 16) as u8,
            (rate >> 8) as u8,
            rate as u8,
        ]
    }
}

/// The SBC capability event's fields: subevent, cid, SEID, media type,
/// then the bitmaps and the bitpool range (12111111111)
pub(crate) fn sbc_fields(p: &[u8]) -> SbcFields {
    let at = |i: usize| u8_at(p, i).unwrap_or(0);
    SbcFields {
        sampling_frequency: at(7),
        channel_mode: at(8),
        block_length: at(9),
        subbands: at(10),
        allocation_method: at(11),
        min_bitpool: at(12),
        max_bitpool: at(13),
    }
}

/// The AAC capability event's fields: subevent, cid, SEID, media type,
/// object types, frequencies, channels, bit rate, VBR, DRC (1211121311)
pub(crate) fn aac_fields(p: &[u8]) -> AacFields {
    let at = |i: usize| u8_at(p, i).unwrap_or(0);
    AacFields {
        object_types: at(7),
        sampling_frequency: le16(p, 8).unwrap_or(0),
        channels: at(10),
        bit_rate: le24(p, 11).unwrap_or(0),
        vbr: at(14) != 0,
        drc: at(15) != 0,
    }
}

/// The raw codec capability in an A2DP capability event of BTstack's (SBC,
/// AAC or another codec); None for any other event, or one without its
/// codec information
pub(crate) fn raw_sep(p: &[u8]) -> Option<RawSep> {
    let seid = u8_at(p, 5).unwrap_or(0);
    match subevent(p)? {
        A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_SBC_CAPABILITY => {
            Some(RawSep { seid, codec_type: CODEC_TYPE_SBC, info: sbc_fields(p).info() })
        }
        A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_MPEG_AAC_CAPABILITY => {
            Some(RawSep { seid, codec_type: CODEC_TYPE_AAC, info: aac_fields(p).info() })
        }
        A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_OTHER_CAPABILITY => {
            // 12112LV: ... media type, codec type, length, information. The
            // length is the remote's; BTstack copies at most 30 bytes
            // (AVDTP_MAX_MEDIA_CODEC_INFORMATION_LENGTH): aptX Adaptive's
            // 40 arrive cut to 30, which still hold all it uses
            let len = le16(p, 9).unwrap_or(0) as usize;
            let info = p.get(11..).map(|rest| &rest[..len.min(rest.len())])?;
            Some(RawSep { seid, codec_type: u8_at(p, 7).unwrap_or(0xFF), info: info.to_vec() })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use a2dp_caps::caps::{AacCapabilities, RemoteCaps, SbcCapabilities};

    use super::*;

    /// BTstack's SBC capability event of `info` (avdtp_util.c, as A2DP
    /// re-emits it)
    fn sbc_event(seid: u8, info: [u8; 4]) -> Vec<u8> {
        let mut e = vec![HCI_EVENT_A2DP_META, 12, A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_SBC_CAPABILITY, 0x41, 0x00];
        e.extend_from_slice(&[seid, 0x00]);
        e.extend_from_slice(&[info[0] >> 4, info[0] & 0x0F, info[1] >> 4, (info[1] & 0x0F) >> 2, info[1] & 0x03]);
        e.extend_from_slice(&[info[2], info[3]]);
        e
    }

    /// BTstack's AAC capability event of `info`
    fn aac_event(seid: u8, info: [u8; 6]) -> Vec<u8> {
        let freq = (u16::from(info[1]) << 4) | u16::from(info[2] >> 4);
        let rate = (u32::from(info[3] & 0x7F) << 16) | (u32::from(info[4]) << 8) | u32::from(info[5]);
        let mut e = vec![HCI_EVENT_A2DP_META, 14, A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_MPEG_AAC_CAPABILITY, 0x41, 0x00];
        e.extend_from_slice(&[seid, 0x00, info[0] >> 1]);
        e.extend_from_slice(&freq.to_le_bytes());
        e.push(info[2] & 0x0F);
        e.extend_from_slice(&rate.to_le_bytes()[..3]);
        e.extend_from_slice(&[info[3] >> 7, info[0] & 0x01]);
        e
    }

    /// What the stack fed RemoteCaps before: the event's fields
    fn old_sbc(p: &[u8]) -> SbcCapabilities {
        let f = sbc_fields(p);
        SbcCapabilities {
            sampling_frequency: f.sampling_frequency,
            channel_mode: f.channel_mode,
            block_length: f.block_length,
            subbands: f.subbands,
            allocation_method: f.allocation_method,
            min_bitpool: f.min_bitpool,
            max_bitpool: f.max_bitpool,
        }
    }

    fn old_aac(p: &[u8]) -> AacCapabilities {
        let f = aac_fields(p);
        AacCapabilities {
            object_types: f.object_types,
            sampling_frequency: f.sampling_frequency,
            channels: f.channels,
            bit_rate: f.bit_rate,
            vbr: f.vbr,
        }
    }

    #[test]
    fn sbc_capabilities_come_back_as_the_device_sent_them() {
        // Every first and second byte (all bits set, none set and all
        // between), with odd bitpool ranges
        for (min, max) in [(2, 53), (0, 255), (250, 2), (2, 250), (29, 29)] {
            for b0 in 0..=255u8 {
                for b1 in 0..=255u8 {
                    let info = [b0, b1, min, max];
                    let event = sbc_event(3, info);
                    let sep = raw_sep(&event).expect("an SBC capability");
                    assert_eq!((sep.seid, sep.codec_type, sep.info.as_slice()), (3, CODEC_TYPE_SBC, &info[..]));
                    let mut before = RemoteCaps::default();
                    before.add_sbc_caps(3, old_sbc(&event));
                    let mut now = RemoteCaps::default();
                    assert_eq!(now.add_raw(sep.seid, sep.codec_type, &sep.info), None);
                    assert_eq!(now, before, "{info:02X?}");
                }
            }
        }
    }

    #[test]
    fn aac_capabilities_come_back_as_the_device_sent_them() {
        let check = |info: [u8; 6]| {
            let event = aac_event(2, info);
            let sep = raw_sep(&event).expect("an AAC capability");
            assert_eq!((sep.seid, sep.codec_type, sep.info.as_slice()), (2, CODEC_TYPE_AAC, &info[..]));
            let mut before = RemoteCaps::default();
            before.add_aac_caps(2, old_aac(&event));
            let mut now = RemoteCaps::default();
            assert_eq!(now.add_raw(sep.seid, sep.codec_type, &sep.info), None);
            assert_eq!(now, before, "{info:02X?}");
        };
        // Each object type set (with and without DRC), all and none
        for b0 in 0..=255u8 {
            check([b0, 0x01, 0x8C, 0x84, 0xE2, 0x00]);
        }
        // Every sampling frequency bitmap with every channel bitmap
        for freq in 0..0x1000u16 {
            for channels in 0..16u8 {
                check([0x80, (freq >> 4) as u8, ((freq & 0x0F) as u8) << 4 | channels, 0x00, 0x00, 0x00]);
            }
        }
        // Bit rates (0 = not given, the largest of 23 bits), VBR or not,
        // MPEG-2 and MPEG-4 AAC-LC
        for rate in [0u32, 1, 128_000, 256_000, 320_000, 0x40_0000, 0x7F_FFFF] {
            for vbr in [false, true] {
                for object in [0x80, 0x40, 0xC0] {
                    let b3 = (u8::from(vbr) << 7) | (rate >> 16) as u8;
                    check([object, 0x01, 0x8C, b3, (rate >> 8) as u8, rate as u8]);
                }
            }
        }
        // Spread over everything else
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let b = x.to_le_bytes();
            check([b[0], b[1], b[2], b[3], b[4], b[5]]);
        }
    }

    #[test]
    fn a_vendor_capability_is_handed_up_as_btstack_copied_it() {
        // 12112LV: ... media type, codec type, length (the remote's), the
        // information BTstack kept (at most 30 bytes)
        let ldac = [0x2D, 0x01, 0x00, 0x00, 0xAA, 0x00, 0x3C, 0x07];
        let mut event = vec![HCI_EVENT_A2DP_META, 0, A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_OTHER_CAPABILITY, 0x41, 0x00];
        event.extend_from_slice(&[6, 0x00, 0xFF, 0x00, ldac.len() as u8, 0x00]);
        event.extend_from_slice(&ldac);
        let sep = raw_sep(&event).unwrap();
        assert_eq!((sep.seid, sep.codec_type, sep.info.as_slice()), (6, 0xFF, &ldac[..]));
        // aptX Adaptive's 40 bytes, cut to 30
        let mut long = vec![HCI_EVENT_A2DP_META, 0, A2DP_SUBEVENT_SIGNALING_MEDIA_CODEC_OTHER_CAPABILITY, 0x41, 0x00];
        long.extend_from_slice(&[4, 0x00, 0xFF, 0x00, 40, 0x00]);
        long.extend_from_slice(&[0xD7; 30]);
        assert_eq!(raw_sep(&long).unwrap().info.len(), 30);
        // Other events carry no capability
        assert_eq!(raw_sep(&[HCI_EVENT_A2DP_META, 3, A2DP_SUBEVENT_SIGNALING_CAPABILITIES_COMPLETE, 0x41, 0]), None);
    }
}
