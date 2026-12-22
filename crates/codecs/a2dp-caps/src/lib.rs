//! A2DP codec identities and capability negotiation, without encoders.
//!
//! - [`CodecKind`]: the A2DP codecs BlueCaster can stream, their names,
//!   keys and the order Auto picks them in ([`AutoOrder`]); [`Quality`].
//! - [`caps`]: codec information of the local stream endpoints, parsing of
//!   the remote's capabilities, the configuration sent with
//!   SET_CONFIGURATION, and the codec choice (Auto).
//! - [`sbc`]: the SBC setup the negotiation and the encoder share.
//! - [`dev`]: the developer-mode overrides (one global for the program).
//!
//! The Bluetooth stack (bt-host) negotiates with this crate alone, and the
//! encoders (crate codec) re-export it at their old paths. So no encoder,
//! no C library and no stack may be added here: only codec facts and
//! negotiation. Which encoders the program has comes in through the cargo
//! features of the same names as codec's ([`CodecKind::available`]).
//! An interim home: each codec family is to own its part later.

#![forbid(unsafe_code)]

pub mod caps;
pub mod dev;
pub mod sbc;

use std::fmt;

/// The A2DP codecs BlueCaster can stream
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodecKind {
    Sbc,
    /// High-bitrate SBC as PipeWire / Android custom ROMs call it: dual
    /// channel, 16 blocks, 8 subbands, loudness, a high bitpool
    SbcXq,
    Aac,
    Aptx,
    AptxHd,
    AptxLl,
    Ldac,
    LhdcV5,
    /// CSR FastStream: SBC frames (joint stereo, bitpool 29) with neither a
    /// media payload header nor an RTP header; music direction only
    FastStream,
    Opus,
    /// PipeWire's own A2DP Opus ("Opus 05", vendor 0x000005F1 / codec
    /// 0x1005), stereo music direction only; never Auto's choice
    Opus05,
    /// aptX Adaptive (vendor 0x000000D7 / codec 0x00AD), 48 / 96 kHz
    /// stereo, HQ or low latency ([`Quality::LowLatency`]); Auto's choice
    /// after LHDC V5 and LDAC (issue #86, confirmed on an EarFun Air Pro 4+)
    AptxAdaptive,
    /// Samsung Scalable Codec, in its 24-bit modes the Samsung Seamless
    /// Codec (vendor 0x00000075 / codec 0x0103): Galaxy Buds. 44.1 / 48 kHz
    /// 16-bit, 48 kHz 24-bit, 96 kHz 24-bit, stereo. Only in developer mode
    /// and never Auto's choice: not verified with Galaxy Buds (issue #700)
    Ssc,
}

/// A device's codec order (its profile's `codec_order`, issue #86 round 8):
/// the codecs of [`CodecKind::AUTO_PRIORITY`] in the order the user dragged
/// the device's cards into on the Codecs screen (with Auto-select off); the
/// default is that list, highest sound quality first. Auto takes the first
/// one the device offers, and so does a chosen codec the device does not
/// offer (the fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoOrder([CodecKind; 10]);

impl Default for AutoOrder {
    fn default() -> Self {
        AutoOrder(CodecKind::AUTO_PRIORITY)
    }
}

impl AutoOrder {
    /// From codec keys: those of AUTO_PRIORITY in the order given (others
    /// and repeats left out), then any missing in their default order. An
    /// empty list is the default order.
    pub fn from_keys<S: AsRef<str>>(keys: &[S]) -> AutoOrder {
        let mut order = Vec::with_capacity(CodecKind::AUTO_PRIORITY.len());
        let given = keys.iter().filter_map(|k| CodecKind::from_key(k.as_ref()));
        for k in given.chain(CodecKind::AUTO_PRIORITY) {
            if CodecKind::AUTO_PRIORITY.contains(&k) && !order.contains(&k) {
                order.push(k);
            }
        }
        AutoOrder(order.try_into().unwrap_or(CodecKind::AUTO_PRIORITY))
    }

    pub fn codecs(&self) -> [CodecKind; 10] {
        self.0
    }

    pub fn is_default(&self) -> bool {
        self.0 == CodecKind::AUTO_PRIORITY
    }

    /// Where the codec stands (0 = first). Opus 05 stands with Opus,
    /// FastStream and SSC after the last.
    pub fn rank(&self, kind: CodecKind) -> usize {
        let at = |k: CodecKind| self.0.iter().position(|&c| c == k).unwrap_or(0);
        match kind {
            CodecKind::Opus05 => at(CodecKind::Opus),
            CodecKind::FastStream | CodecKind::Ssc => self.0.len(),
            k => at(k),
        }
    }

    /// The codec names in order, for the log
    pub fn names(&self) -> String {
        self.0.iter().map(|k| k.name()).collect::<Vec<_>>().join(" > ")
    }
}

impl CodecKind {
    pub const ALL: [CodecKind; 13] = [
        CodecKind::Ldac,
        CodecKind::AptxHd,
        CodecKind::AptxLl,
        CodecKind::Aptx,
        CodecKind::SbcXq,
        CodecKind::Sbc,
        CodecKind::Aac,
        CodecKind::LhdcV5,
        CodecKind::Opus,
        CodecKind::Opus05,
        CodecKind::FastStream,
        CodecKind::AptxAdaptive,
        CodecKind::Ssc,
    ];

    /// The choice of "Auto", highest sound quality first (issue #86): LHDC
    /// V5, LDAC, aptX Adaptive, Opus (Android's A2DP Opus, 256 kbps stereo),
    /// aptX HD, aptX, then aptX Low Latency (aptX's bit rate, for latency),
    /// AAC, SBC XQ and SBC. SBC XQ stays below AAC: it carries more bits,
    /// but AAC sounds better per bit and SBC XQ has trouble with some
    /// frequencies. A chosen codec the device does not offer falls back
    /// to the first one here the device offers ([`caps::choose`]). FastStream is not here: it sounds
    /// worse than SBC, so it is used only when chosen. Neither is Opus 05:
    /// only PipeWire implements it (as a sink too), it is not verified with
    /// one, and a PipeWire sink offers Android's Opus as well from PipeWire
    /// 1.2 on. Nor SSC: not verified with Galaxy Buds (issue #700).
    pub const AUTO_PRIORITY: [CodecKind; 10] = [
        CodecKind::LhdcV5,
        CodecKind::Ldac,
        CodecKind::AptxAdaptive,
        CodecKind::Opus,
        CodecKind::AptxHd,
        CodecKind::Aptx,
        CodecKind::AptxLl,
        CodecKind::Aac,
        CodecKind::SbcXq,
        CodecKind::Sbc,
    ];

    /// Where the codec stands in [`CodecKind::AUTO_PRIORITY`] (0 = best).
    /// Opus 05 stands with Opus, FastStream and SSC below SBC, so a fallback from
    /// them still goes down the list.
    pub fn quality_rank(self) -> usize {
        AutoOrder::default().rank(self)
    }

    /// Display name (as v1 shows it)
    pub fn name(self) -> &'static str {
        match self {
            CodecKind::Sbc => "SBC",
            CodecKind::SbcXq => "SBC XQ",
            CodecKind::Aac => "AAC",
            CodecKind::Aptx => "aptX",
            CodecKind::AptxHd => "aptX HD",
            CodecKind::AptxLl => "aptX Low Latency",
            CodecKind::Ldac => "LDAC",
            CodecKind::LhdcV5 => "LHDC V5",
            CodecKind::Opus => "Opus",
            CodecKind::Opus05 => "Opus 05",
            CodecKind::FastStream => "FastStream",
            CodecKind::AptxAdaptive => "aptX Adaptive",
            CodecKind::Ssc => "SSC",
        }
    }

    /// Key in profiles.json and on the command line
    pub fn key(self) -> &'static str {
        match self {
            CodecKind::Sbc => "sbc",
            CodecKind::SbcXq => "sbcxq",
            CodecKind::Aac => "aac",
            CodecKind::Aptx => "aptx",
            CodecKind::AptxHd => "aptxhd",
            CodecKind::AptxLl => "aptxll",
            CodecKind::Ldac => "ldac",
            CodecKind::LhdcV5 => "lhdcv5",
            CodecKind::Opus => "opus",
            CodecKind::Opus05 => "opus05",
            CodecKind::FastStream => "faststream",
            CodecKind::AptxAdaptive => "aptxad",
            CodecKind::Ssc => "ssc",
        }
    }

    pub fn from_key(key: &str) -> Option<CodecKind> {
        CodecKind::ALL.into_iter().find(|c| c.key().eq_ignore_ascii_case(key))
    }

    /// Bytes of the A2DP media payload header in front of the codec frames:
    /// SBC (XQ too), LDAC and Opus (both) 1 (frame count), LHDC V5 2 (frame
    /// count, sequence), the others none
    pub fn media_header_len(self) -> usize {
        match self {
            CodecKind::Sbc | CodecKind::SbcXq | CodecKind::Ldac | CodecKind::Opus | CodecKind::Opus05 => 1,
            CodecKind::LhdcV5 => 2,
            _ => 0,
        }
    }

    /// Android's Opus or PipeWire's Opus 05: the same libopus encoder and
    /// packets (one frame per packet behind a 1-byte frame count)
    pub fn is_opus(self) -> bool {
        matches!(self, CodecKind::Opus | CodecKind::Opus05)
    }

    /// Classic aptX, aptX LL and FastStream go out without an RTP header
    /// (Android A2DP_APTX_OFFSET, PipeWire); all others with BTstack's.
    /// aptX Adaptive has an RTP header of its own, which its encoder writes
    /// (the timestamp and SSRC carry codec information), so BTstack adds
    /// none either.
    pub fn uses_rtp(self) -> bool {
        !matches!(self, CodecKind::Aptx | CodecKind::AptxLl | CodecKind::FastStream | CodecKind::AptxAdaptive)
    }

    /// Highest capture sample rate the codec takes
    pub fn max_sample_rate(self) -> u32 {
        match self {
            CodecKind::Ldac | CodecKind::AptxAdaptive | CodecKind::Ssc => 96000,
            CodecKind::LhdcV5 => 192000,
            _ => 48000,
        }
    }

    /// Only in developer mode (issue #86): PipeWire's Opus 05, which only
    /// PipeWire implements and which is not verified with one. Otherwise
    /// the app neither shows it nor uses it: a device's is left out as if
    /// it did not offer it ([`caps::RemoteCaps::without_developer_codecs`]).
    pub fn developer_only(self) -> bool {
        matches!(self, CodecKind::Opus05)
    }

    /// Whether the encoder for this codec is built in
    pub fn available(self) -> bool {
        match self {
            CodecKind::Sbc | CodecKind::SbcXq | CodecKind::FastStream => true,
            CodecKind::Aac => cfg!(feature = "aac"),
            CodecKind::Aptx | CodecKind::AptxHd | CodecKind::AptxLl => cfg!(feature = "aptx"),
            CodecKind::Ldac => cfg!(feature = "ldac"),
            CodecKind::LhdcV5 => cfg!(feature = "lhdcv5"),
            CodecKind::Opus | CodecKind::Opus05 => cfg!(feature = "opus"),
            CodecKind::AptxAdaptive => cfg!(feature = "aptx-adaptive"),
            CodecKind::Ssc => cfg!(feature = "ssc"),
        }
    }
}

impl fmt::Display for CodecKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Quality mode (codec-specific meaning, as in v1). Since issue #86 each
/// codec offers only some ([`Quality::for_codec`]); the encoders still map
/// every one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    /// LDAC 990 kbps, SBC bitpool 53, SBC XQ ~552 kbps, AAC 256 kbps,
    /// LHDC V5 1000 kbps, Opus 256 kbps, SSC 192 kbps (96 kHz: 584 kbps)
    #[default]
    High,
    /// LDAC 660 kbps, SBC bitpool 35, SBC XQ ~505 kbps, AAC 192 kbps, Opus
    /// 192 kbps
    Standard,
    /// LDAC 330 kbps, SBC bitpool 19, SBC XQ ~385 kbps, AAC 128 kbps, Opus
    /// 128 kbps
    Mobile,
    /// LHDC V5 only (900 kbps); other codecs treat it as High
    MediumHigh,
    /// aptX Adaptive only: its low latency mode (~265 kbps); other codecs
    /// treat it as High
    LowLatency,
}

impl Quality {
    /// "hq" / "sq" / "mq" / "mhq" / "ll" (profiles.json)
    pub fn from_key(key: &str) -> Quality {
        match key {
            "sq" => Quality::Standard,
            "mq" => Quality::Mobile,
            "mhq" => Quality::MediumHigh,
            "ll" => Quality::LowLatency,
            _ => Quality::High,
        }
    }

    /// The quality a `kind` stream runs with (issue #86): LDAC and LHDC V5
    /// offer High, Medium (Standard) and Low (Mobile), LHDC V5 also
    /// Medium-High (900 kbps, as Android; issue #203), aptX Adaptive High
    /// and Low Latency, every other codec High only (its highest bit rate
    /// the device takes; ABR / VBR does the rest). A quality the codec no
    /// longer offers (a profile saved before, the CLI's -q) is High.
    pub fn for_codec(self, kind: CodecKind) -> Quality {
        match (kind, self) {
            (CodecKind::Ldac | CodecKind::LhdcV5, Quality::Standard | Quality::Mobile) => self,
            (CodecKind::LhdcV5, Quality::MediumHigh) => self,
            (CodecKind::AptxAdaptive, Quality::LowLatency) => self,
            _ => Quality::High,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Quality::High => "hq",
            Quality::Standard => "sq",
            Quality::Mobile => "mq",
            Quality::MediumHigh => "mhq",
            Quality::LowLatency => "ll",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qualities_each_codec_offers() {
        use Quality::*;
        for q in [Standard, Mobile] {
            assert_eq!(q.for_codec(CodecKind::Ldac), q);
            assert_eq!(q.for_codec(CodecKind::LhdcV5), q);
        }
        // LHDC V5's Medium-High is back (issue #203); LDAC has none
        assert_eq!(MediumHigh.for_codec(CodecKind::LhdcV5), MediumHigh);
        assert_eq!(MediumHigh.for_codec(CodecKind::Ldac), High);
        assert_eq!(LowLatency.for_codec(CodecKind::AptxAdaptive), LowLatency);
        for q in [Standard, Mobile, MediumHigh] {
            assert_eq!(q.for_codec(CodecKind::AptxAdaptive), High, "{q:?}");
        }
        for kind in
            [CodecKind::Aac, CodecKind::Sbc, CodecKind::SbcXq, CodecKind::Opus, CodecKind::Opus05, CodecKind::Ssc]
        {
            for q in [Standard, Mobile, MediumHigh, LowLatency] {
                assert_eq!(q.for_codec(kind), High, "{kind:?} {q:?}");
            }
        }
    }
}
