//! The encoder contract of BlueCaster's codecs, shared by every codec
//! family crate (codec-sbc, codec-aac, ...) and by crate codec, the
//! registry that builds them.
//!
//! - [`Encoder`]: what the encode thread drives. One call encodes
//!   [`Encoder::pcm_frames_per_encode`] PCM frames.
//! - [`EncoderConfig`] with [`PeerParams`], [`Pcm`] / [`PcmFormat`],
//!   [`Encoded`], [`EncoderDetails`] and [`EncoderError`].
//! - [`abr`]: the stall memory that more than one codec's adaptive bit rate
//!   uses.
//! - [`packet`]: [`PacketRules`], how a codec's output goes into A2DP media
//!   packets (each family implements its own; [`Encoder::packet_rules`]).
//! - [`Codec`]: a codec's descriptor, its negotiation ([`Negotiate`]) and
//!   its encoder; each family implements it, crate codec hands them out.
//!
//! Nothing codec-specific may be added here: no encoder, no C library, no
//! unsafe code, no table or rule of one codec. A helper that only one codec
//! uses lives in that codec's crate. [`PeerParams`] is the one exception for
//! now: a flat struct with a field group per codec, to be split per codec
//! later.

#![forbid(unsafe_code)]

pub mod abr;
pub mod packet;

pub use a2dp_caps::caps::Asks;
use a2dp_caps::sbc;
pub use a2dp_caps::{Accept, CodecKind, Listed, Negotiate, Offer, Quality, Refusal, Retry, Setup, StreamAsk};
pub use packet::{PacketLayout, PacketRules, PacketState, PayloadLimits};

/// Sample format an encoder takes (interleaved)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmFormat {
    /// 16-bit signed
    I16,
    /// 32-bit signed, MSB-aligned (24-bit codecs use the top 24 bits)
    I32,
}

impl PcmFormat {
    pub fn bytes(self) -> usize {
        match self {
            PcmFormat::I16 => 2,
            PcmFormat::I32 => 4,
        }
    }
}

/// Interleaved PCM handed to [`Encoder::encode`]
#[derive(Debug, Clone, Copy)]
pub enum Pcm<'a> {
    I16(&'a [i16]),
    I32(&'a [i32]),
}

impl Pcm<'_> {
    pub fn samples(&self) -> usize {
        match self {
            Pcm::I16(s) => s.len(),
            Pcm::I32(s) => s.len(),
        }
    }
}

/// What the remote's capabilities add to the encoder setup
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PeerParams {
    /// LHDC V5: the sink's bit rate limits (codec info byte 7, bits 7..4)
    pub lhdcv5_bitrate_limits: u8,
    /// SBC / SBC XQ: the sink's SBC bitpool range (0 = not known); the
    /// encoder keeps its bitpool within it
    pub sbc_min_bitpool: u8,
    pub sbc_max_bitpool: u8,
    /// SBC / SBC XQ: the bitpool the profile (or a further headphone's
    /// budget, more headphones) asks for (0 = by quality),
    /// still within the sink's range
    pub sbc_bitpool: u8,
    /// SBC / SBC XQ: blocks, subbands, allocation and channel mode, those
    /// of the SET_CONFIGURATION (`codec::caps::RemoteCaps::sbc_params`)
    pub sbc: sbc::SbcParams,
    /// SBC XQ: settings not held to the sink's list, its bitpool up to
    /// SBC's 53 instead of [`sbc::xq_max_bitpool`] (issue #86)
    pub sbc_unlisted: bool,
    /// Opus / Opus 05: the frame duration configured, 10 or 20 ms (0 = 20)
    pub opus_frame_ms: u8,
    /// Opus / Opus 05: the channels configured on the wire, 1 or 2 (0 = as
    /// the input); mono input is duplicated for a stereo stream
    pub opus_channels: u8,
    /// Opus 05: the largest bit rate configured, in bps (0 = no limit)
    pub opus_max_bitrate: u32,
    /// AAC: the largest bit rate configured, or a further headphone's
    /// budget (more headphones), in bps (0 = no limit)
    pub aac_max_bitrate: u32,
    /// aptX Adaptive: the sink is R2 (its codec information has the
    /// capability extension), which changes the bitstream and the tables
    pub aptxad_r2: bool,
    /// aptX Adaptive configured source-timed (the RTP
    /// timestamp is a time to play on the piconet clock, SSRC
    /// `codec_aptx_adaptive::SSRC_SOURCE_TIMED`)
    pub aptxad_source_timed: bool,
    /// aptX Adaptive, source-timed: the piconet clock in µs and when it was
    /// read (None: no reading, the encoder is unavailable)
    pub aptxad_link_clock: Option<(u32, std::time::Instant)>,
    /// LHDC V5: low latency is in the configuration (asked for and listed
    /// by the sink): the encoder runs every 10 ms instead of 20
    pub lhdcv5_low_latency: bool,
    /// SSC: the configuration has the unlimited-bit-rate flag (the sink
    /// lists it): up to 192 kbps at 44.1 / 48 kHz instead of 128
    pub ssc_unlimited: bool,
}

/// Encoder setup, fixed for a stream
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncoderConfig {
    pub sample_rate: u32,
    /// 1 or 2
    pub channels: u32,
    pub quality: Quality,
    /// Media payload size per packet, RTP header excluded (the stream's MTU
    /// after the media packet size limit)
    pub mtu: u16,
    /// 16 or 24: LDAC, aptX HD, LHDC V5 and SSC take 24-bit PCM (as I32)
    pub bits_per_sample: u8,
    /// Adaptive bit rate (LDAC, LHDC V5, SSC, SBC and SBC XQ: the bitpool)
    pub abr: bool,
    pub peer: PeerParams,
}

/// What an encoder runs with besides its bit rate (Diagnostics)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncoderDetails {
    /// Bytes of every codec frame, when they all have the same length
    /// (SBC under ABR: of the frames encoded now)
    pub frame_bytes: Option<u32>,
    /// SBC, SBC XQ and FastStream: the frame setup, with the bitpool the
    /// encoder uses
    pub sbc: Option<sbc::SbcConfig>,
    /// SBC, SBC XQ under ABR: the range the bitpool moves in (floor,
    /// ceiling)
    pub sbc_abr: Option<(u8, u8)>,
}

/// One [`Encoder::encode`] call's output
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Encoded {
    /// Bytes written to the output
    pub bytes: usize,
    /// Codec frames in them (counted in the media payload header; 0 while an
    /// encoder that buffers input has nothing to emit)
    pub frames: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum EncoderError {
    #[error("{0} is not built into this version")]
    NotAvailable(CodecKind),
    #[error("{codec}: unsupported configuration: {what}")]
    Unsupported { codec: CodecKind, what: String },
    #[error("{codec}: encoder initialization failed: {what}")]
    Init { codec: CodecKind, what: String },
    #[error("{codec}: encoding failed: {what}")]
    Encode { codec: CodecKind, what: String },
    #[error("output buffer too small ({have} < {need} bytes)")]
    OutputTooSmall { have: usize, need: usize },
    #[error("expected {expected} samples, got {got}")]
    InputLength { expected: usize, got: usize },
}

/// An A2DP encoder. Created per stream, used on the encode thread only.
/// `encode` must not allocate.
pub trait Encoder: Send {
    fn kind(&self) -> CodecKind;

    /// Sample format of the input
    fn pcm_format(&self) -> PcmFormat;

    /// PCM frames (samples per channel) one `encode` call consumes
    fn pcm_frames_per_encode(&self) -> usize;

    /// PCM frames one codec frame of [`Encoded::frames`] stands for. The
    /// RTP timestamp advances by this per frame sent, so it stays exact
    /// when an encoder buffers input (LDAC).
    fn pcm_frames_per_codec_frame(&self) -> usize {
        self.pcm_frames_per_encode()
    }

    /// Largest output of one `encode` call, for sizing the buffer
    fn max_output_bytes(&self) -> usize;

    /// How this codec's output goes into media packets; called once per
    /// stream, before the first packet
    fn packet_rules(&self) -> Box<dyn PacketRules>;

    /// Encodes `pcm_frames_per_encode() * channels` samples into `out`
    fn encode(&mut self, pcm: Pcm<'_>, out: &mut [u8]) -> Result<Encoded, EncoderError>;

    /// Current bit rate in kbps
    fn bitrate_kbps(&self) -> u32;

    /// The device's maximum bit rate lowered the fixed bit rate the quality
    /// mode asked for (LHDC V5 only; never under ABR)
    fn bitrate_capped(&self) -> bool {
        false
    }

    /// The packets are timed by the link's clock (aptX Adaptive
    /// source-timed): the encode thread then hands each reading of it to
    /// [`Encoder::link_clock`]
    fn wants_link_clock(&self) -> bool {
        false
    }

    /// A later reading of the link's clock than
    /// [`PeerParams::aptxad_link_clock`]: its µs and when it was read
    fn link_clock(&mut self, _reading: (u32, std::time::Instant)) {}

    /// Adaptive bit rate step with the send queue depth (packets waiting);
    /// called by the encode thread when [`EncoderConfig::abr`] is set
    fn abr_adjust(&mut self, _queue_depth: u32) {}

    /// Adaptive bit rate is running: asked for and set up (LDAC keeps a
    /// fixed quality when its ABR module fails to start)
    fn abr_active(&self) -> bool {
        false
    }

    /// The encoder wants [`Encoder::abr_adjust`] with the
    /// queue depth although ABR is off (LHDC V5's queue guard under low
    /// latency). The encode thread then calls it as under ABR; the stream
    /// info still says ABR off.
    fn queue_guard_active(&self) -> bool {
        false
    }

    /// Puts ABR back to where a stream starts (after a reconnect: what the
    /// old link's queue made it do says nothing about the new one)
    fn abr_reset(&mut self) {}

    /// The link carries less for a while: the lowest bit rate while `on`,
    /// the one configured again after. False when the encoder has none to
    /// go down to (or ABR does it already).
    fn reduce(&mut self, _on: bool) -> bool {
        false
    }

    /// The setup for Diagnostics; nothing beyond the bit rate by default
    fn details(&self) -> EncoderDetails {
        EncoderDetails::default()
    }
}

/// How tight a further headphone's share of the radio is (more
/// headphones): each codec takes its own bit rate for it
/// ([`Codec::apply_budget`])
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetLevel {
    Modest,
    /// After sustained drops
    Low,
}

/// What a bit rate test can step for a stream ([`Codec::rate_steps`])
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RateSteps {
    /// A set bit rate in kbps within `range` (codec::dev's rate of the
    /// codec); `marks` are the rates a plan offers besides the packet-size
    /// boundaries
    Kbps { range: std::ops::RangeInclusive<u32>, marks: &'static [u32] },
    /// The codec's fixed quality modes: (kbps, quality), lowest first
    Qualities(&'static [(u32, Quality)]),
    /// The bitpool within the range (the packet-size boundaries come from
    /// the packetizer)
    Bitpool(std::ops::RangeInclusive<u8>),
}

/// A codec's descriptor: how it negotiates ([`Negotiate`]), sets up and
/// builds its encoder. One static per codec in its family's crate; crate
/// codec's registry hands it out by kind. Called when a stream is set up,
/// never per packet.
pub trait Codec: Negotiate {
    /// The encoder for a stream set up as `config`
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError>;

    /// Fills the codec's own fields of `peer` (the others are set) from the
    /// sink's `offer` (the one the codec reads), for a stream of `channels`
    /// input channels configured with `asks`, as the SET_CONFIGURATION took
    /// them. Returns notes on a setting the sink does not list (English,
    /// for the log).
    fn peer(
        &self,
        _offer: &Offer,
        _ask: &StreamAsk,
        _channels: u32,
        _asks: Asks,
        _peer: &mut PeerParams,
    ) -> Vec<String> {
        Vec::new()
    }

    /// The stream's adaptive bit rate, by the profile (`ask`) and the
    /// configuration's `asks`: by default the profile's switch where the
    /// encoder has one ([`Negotiate::abr_capable`])
    fn stream_abr(&self, ask: &StreamAsk, _asks: Asks) -> bool {
        ask.abr && self.abr_capable()
    }

    /// `peer` has a largest bit rate (or bitpool) the sink lists, which
    /// developer mode may ignore
    fn sink_max_listed(&self, _peer: &PeerParams) -> bool {
        false
    }

    /// The bit rate of a further headphone's stream within `level`
    /// (more headphones): nothing by default
    fn apply_budget(&self, _level: BudgetLevel, _config: &mut EncoderConfig) {}

    /// What the encoder's low latency mode is called when it runs in one
    /// that wants packets to wait less in the send queue (English, for the
    /// log); None when it does not
    fn low_latency(&self, _peer: &PeerParams) -> Option<&'static str> {
        None
    }

    /// What a bit rate test can step for a stream set up as `config`; None
    /// when nothing
    fn rate_steps(&self, _config: &EncoderConfig) -> Option<RateSteps> {
        None
    }

    /// Codec frames in one packet at a set bit rate of `kbps`, when that
    /// varies with the rate and the encoder's details do not say it (LHDC
    /// V5's frames vary in length)
    fn frames_per_packet_at(&self, _config: &EncoderConfig, _kbps: u32) -> Option<u32> {
        None
    }
}
