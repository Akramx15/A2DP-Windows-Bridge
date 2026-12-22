//! The negotiation half of a codec's descriptor: [`Negotiate`].
//!
//! Each codec family implements it in its own crate (codec-sbc, codec-ldac,
//! ...), beside its encoder, and crate codec hands the descriptors out by
//! kind (`codec::descriptor`). A codec that is not built in has none. The
//! methods run when a stream is set up, never per packet.
//!
//! A device's offer of a codec reaches it as raw codec information
//! ([`Offer`]), which the family reads itself: whether it takes it
//! ([`Negotiate::accept`]), what it lists ([`Negotiate::listed`]) and the
//! bytes of the configuration ([`Negotiate::configure`]). Crate codec's
//! `RemoteCaps` holds the offers and asks the families. Some families still
//! read a device's capabilities through [`Remote`] while their parsing
//! moves over, one family at a time.

use crate::caps::{Asks, ConfigError, ConfigRequest, LocalEndpoint};
use crate::sbc::SbcParams;
use crate::{CodecKind, Quality};

/// A device's offer of one codec: the stream endpoint (SEP) it is on and
/// its codec information as the device sent it (a vendor codec's from the
/// vendor header on; BTstack hands up at most 30 bytes)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub seid: u8,
    pub info: Vec<u8>,
}

impl Offer {
    /// What a codec reads when the device does not offer it: no bytes,
    /// each of them 0 ([`Offer::byte`])
    pub fn none() -> &'static Offer {
        static NONE: Offer = Offer { seid: 0, info: Vec::new() };
        &NONE
    }

    /// Byte `i` of the codec information, 0 past its end
    pub fn byte(&self, i: usize) -> u8 {
        self.info.get(i).copied().unwrap_or(0)
    }
}

/// How a codec's negotiation takes a capability of its codec
/// ([`Negotiate::accept`])
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accept {
    /// A SEP the codec can stream to (kept unless one is held already,
    /// [`Negotiate::prefer`])
    Taken,
    /// The codec, in a form BlueCaster does not stream (English, for the
    /// log): the SEP to ask when the codec is forced
    Ignored(&'static str),
    /// The codec, whose encoder is not built in and whose offer is not read
    /// (aptX Adaptive): only noted as offered
    NotBuilt,
}

/// A stream's setup as its SET_CONFIGURATION is built from
/// ([`Negotiate::configure`])
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    pub sample_rate: u32,
    /// Input channels (1 or 2)
    pub channels: u32,
    pub bits: u8,
    /// The optional features the profile asks for
    pub asks: Asks,
    /// SBC, SBC XQ: the frame setup the profile asks for
    pub sbc: SbcParams,
    /// The codec's settings are not held to what the sink lists
    /// (`RemoteCaps::unlisted`)
    pub unlisted: bool,
}

/// A device's capabilities as the descriptors read them, implemented by
/// crate codec's `RemoteCaps` (which this crate cannot see). Interim: each
/// method goes once its codec family reads its own codec information, and
/// [`Remote::offer`] is what is left.
pub trait Remote {
    /// The offer `kind` reads (SBC XQ: SBC's); [`Offer::none`] when the
    /// device made none
    fn offer(&self, kind: CodecKind) -> &Offer;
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

    /// The local endpoint the codec streams from (registered when its
    /// encoder is built in); None: it streams on another's (SBC XQ)
    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        None
    }

    /// The A2DP sink tool's endpoint of the codec; None: no decoder
    fn sink_endpoint(&self) -> Option<LocalEndpoint> {
        None
    }

    /// Whether the codec streams to a SEP with this codec information
    fn accept(&self, _info: &[u8]) -> Accept {
        Accept::Taken
    }

    /// Another SEP of the codec is taken while `held` is kept: whether
    /// `new` replaces it (by default the first one stays)
    fn prefer(&self, _held: &Offer, _new: &Offer) -> bool {
        false
    }

    /// The offer held can stream the codec (SBC XQ needs more of SBC's)
    fn usable(&self, _offer: &Offer) -> bool {
        true
    }

    /// The offer with every setting BlueCaster has for the codec, as if
    /// the sink listed them (its codec card's "Show only supported
    /// options" off, issue #86); nothing by default
    fn widen(&self, _offer: &mut Offer) {}

    /// The codec information to take as offered when the codec is forced
    /// on a sink that does not list it: by default the capabilities of the
    /// local endpoint. `listed`: the offer it reads, if the sink made one.
    fn forced(&self, _listed: Option<&Offer>) -> Option<Vec<u8>> {
        self.local_endpoint().map(|ep| ep.caps)
    }

    /// What an offer the codec can stream lists
    fn listed(&self, _offer: &Offer) -> Listed {
        Listed::default()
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

    /// The SET_CONFIGURATION of a stream set up as `setup` to the SEP of
    /// `offer`, which the codec can stream to
    fn configure(&self, _offer: &Offer, _setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        Err(ConfigError::NotOffered(self.kind()))
    }
}
