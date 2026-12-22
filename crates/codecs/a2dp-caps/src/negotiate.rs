//! The negotiation half of a codec's descriptor: [`Negotiate`].
//!
//! Each codec family implements it in its own crate (codec-sbc, codec-ldac,
//! ...), beside its encoder, and crate codec hands the descriptors out by
//! kind (`codec::descriptor`). A codec that is not built in has none. The
//! methods run when a stream is set up, never per packet.
//!
//! For now the families' implementations read a device's capabilities
//! through [`Remote`] (crate codec's `RemoteCaps`); the parsing and the
//! configuration bytes move into the families one by one.

use crate::caps::{Asks, ConfigError, Configuration};
use crate::sbc::SbcParams;
use crate::{CodecKind, Quality};

/// A device's capabilities as the descriptors read them, implemented by
/// crate codec's `RemoteCaps` (which this crate cannot see). Interim: each
/// method goes once its codec family reads its own codec information.
pub trait Remote {
    fn listed_sample_rates(&self, kind: CodecKind) -> Vec<u32>;
    fn listed_bit_depths(&self, kind: CodecKind) -> Vec<u32>;
    fn listed_max_bitrate(&self, kind: CodecKind) -> u32;
    fn configuration_with(
        &self,
        kind: CodecKind,
        sample_rate: u32,
        channels: u32,
        bits_per_sample: u8,
        asks: Asks,
        sbc: SbcParams,
    ) -> Result<Configuration, ConfigError>;
    fn pick_aac_sample_rate(&self, wanted: u32) -> u32;
    fn aac_vbr(&self) -> bool;
    fn aac_max_bitrate(&self) -> u32;
    fn pick_aptx_sample_rate(&self, kind: CodecKind, wanted: u32) -> u32;
    fn pick_aptxad_sample_rate(&self, wanted: u32, quality: Quality) -> u32;
    fn aptxad_r2(&self) -> bool;
    fn pick_ldac_sample_rate(&self, wanted: u32) -> u32;
    fn pick_lhdcv5_sample_rate(&self, wanted: u32) -> u32;
    fn lhdcv5_24bit(&self) -> bool;
    fn lhdcv5_low_latency(&self, asks: Asks) -> bool;
    fn opus_params(&self, kind: CodecKind, channels: u32) -> (u8, u8, u32);
    fn pick_ssc_sample_rate(&self, wanted: u32) -> u32;
    fn ssc_bits(&self, sample_rate: u32, want_16: bool) -> u8;
    fn ssc_unlimited(&self) -> bool;
    fn pick_faststream_sample_rate(&self, wanted: u32) -> u32;
    fn sbc_params(&self, kind: CodecKind, wanted: SbcParams) -> (SbcParams, Vec<String>);
}

/// What a sink lists for one codec, as the codec settings offer it
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    /// Sample rates, lowest first (empty: not said)
    pub rates: Vec<u32>,
    /// Bit depths (empty: not said, or no choice)
    pub depths: Vec<u32>,
    /// The largest bit rate in bps (0 = not said)
    pub max_bitrate: u32,
}

/// What a profile asks of a stream, as each codec's own policy reads it
/// ([`Negotiate::asks`], the encoder's ABR and inputs). Flat for now, with
/// the fields of the codecs that have a setting of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamAsk {
    /// The profile names this codec (not Auto, not a fallback)
    pub named: bool,
    /// The profile's adaptive bit rate switch
    pub abr: bool,
    /// The optional features its codec cards ask for, before any codec or
    /// sink has a say: `vbr` is the ABR switch (AAC's variable bit rate),
    /// the others are the cards' settings
    pub wanted: Asks,
    /// SBC, SBC XQ: the frame setup the profile asks for this codec
    pub sbc: SbcParams,
    /// SBC, SBC XQ: the bitpool the profile asks for each (0 = by quality)
    pub sbc_bitpool: u8,
    pub sbcxq_bitpool: u8,
}

/// How the device refused a SET_CONFIGURATION
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// BTstack or the device refused it
    Refused,
    /// No answer in time, or cancelled
    NoAnswer,
}

/// What a refused SET_CONFIGURATION is worth trying next
/// ([`Negotiate::on_refusal`]). The refusal ends BTstack's A2DP setup of
/// the connection: either retry connects again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Retry {
    /// Nothing: the stream fails
    No,
    /// Another codec with the same rates, channels and bits (SBC XQ, a
    /// dual-channel SBC: plain SBC), when the codec was Auto's or codec
    /// fallback is on
    FallBackTo(CodecKind),
    /// The same configuration on a new connection; `what` was refused
    /// (English, for the log)
    SameAgain { what: &'static str },
}

/// How one codec negotiates a stream with a sink
pub trait Negotiate: Sync {
    fn kind(&self) -> CodecKind;

    /// Highest capture sample rate the codec takes
    fn max_sample_rate(&self) -> u32 {
        self.kind().max_sample_rate()
    }

    /// Only in developer mode ([`CodecKind::developer_only`])
    fn developer_only(&self) -> bool {
        self.kind().developer_only()
    }

    /// The codec whose remote SEP and local endpoint this one streams on
    fn shares_endpoint_of(&self) -> CodecKind {
        self.kind().shares_endpoint_of()
    }

    /// The capture rate a stream to `remote` runs at for the `preferred`
    /// one (the profile's, the source's or Auto's), in `quality`
    fn pick_rate(&self, remote: &dyn Remote, preferred: u32, quality: Quality) -> u32;

    /// The bit depth of a stream at `sample_rate`. `want_16`: the profile
    /// asks for 16-bit, or a 16-bit source is matched (developer mode).
    fn bits(&self, _remote: &dyn Remote, _sample_rate: u32, _want_16: bool) -> u8 {
        16
    }

    /// The encoder has an adaptive bit rate that follows the send queue
    fn abr_capable(&self) -> bool {
        false
    }

    /// A stream may start from a piconet clock reading (aptX Adaptive
    /// source-timed): the stack reads the clock as soon as the device
    /// lists the codec, before the stream is set up
    fn wants_link_clock(&self) -> bool {
        false
    }

    /// What the profile asks of the configuration of this codec's stream:
    /// the optional features of [`Asks`] it has, each where it applies
    /// (none by default)
    fn asks(&self, _ask: &StreamAsk, _remote: &dyn Remote) -> Asks {
        Asks::default()
    }

    /// What to try after the device refused this codec's
    /// SET_CONFIGURATION, which asked for `asks`
    fn on_refusal(&self, _refusal: Refusal, _asks: Asks) -> Retry {
        Retry::No
    }

    /// What `remote` lists for the codec
    fn listed(&self, remote: &dyn Remote) -> Listed {
        let kind = self.kind();
        Listed {
            rates: remote.listed_sample_rates(kind),
            depths: remote.listed_bit_depths(kind),
            max_bitrate: remote.listed_max_bitrate(kind),
        }
    }

    /// The SET_CONFIGURATION of a stream to `remote`
    /// ([`Remote::configuration_with`])
    fn configure(
        &self,
        remote: &dyn Remote,
        sample_rate: u32,
        channels: u32,
        bits: u8,
        asks: Asks,
        sbc: SbcParams,
    ) -> Result<Configuration, ConfigError> {
        remote.configuration_with(self.kind(), sample_rate, channels, bits, asks, sbc)
    }
}
