//! A2DP codecs for BlueCaster.
//!
//! - [`Encoder`]: what the encode thread drives. One call encodes
//!   [`Encoder::pcm_frames_per_encode`] PCM frames.
//! - [`sbc`]: the SBC encoder, ported from Bluedroid to Rust (bit-exact).
//! - LDAC, aptX family, AAC, LHDC V5, Opus (Android's and PipeWire's Opus
//!   05), SSC: safe wrappers of the C encoders
//!   (crates `*-sys`), behind cargo features.
//! - [`aptx_adaptive`]: aptX Adaptive, a pure-Rust encoder (crate
//!   `aptx-adaptive`), behind a cargo feature too.
//! - [`caps`]: codec information of the local stream endpoints, parsing of
//!   the remote's capabilities, the configuration sent with
//!   SET_CONFIGURATION, and the codec choice (Auto).

#![forbid(unsafe_code)]

pub mod abr;
pub mod g722;
pub mod sbc;

#[cfg(feature = "aac")]
pub mod aac;
#[cfg(feature = "aptx")]
pub mod aptx;
#[cfg(feature = "aptx-adaptive")]
pub mod aptx_adaptive;
#[cfg(feature = "lc3")]
pub mod lc3;
#[cfg(feature = "ldac")]
pub mod ldac;
#[cfg(feature = "lhdcv5")]
pub mod lhdcv5;
#[cfg(feature = "opus")]
pub mod opus;
#[cfg(feature = "ssc")]
pub mod ssc;

pub use a2dp_caps::{AutoOrder, CodecKind, Quality, caps, dev};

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
    /// of the SET_CONFIGURATION (`caps::RemoteCaps::sbc_params`)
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
    /// [`aptx_adaptive::SSRC_SOURCE_TIMED`])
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

/// Creates the encoder for `kind`
pub fn create(kind: CodecKind, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
    if !kind.available() {
        return Err(EncoderError::NotAvailable(kind));
    }
    tracing::debug!("codec: creating {kind} encoder: {config:?}");
    let encoder = create_inner(kind, config);
    match &encoder {
        Ok(e) => tracing::debug!(
            "codec: {kind} encoder ready: {:?} input, {} frames per encode, {} per codec frame, up to {} bytes per \
             encode, {} kbps, abr {}, bit rate capped {}, {:?}",
            e.pcm_format(),
            e.pcm_frames_per_encode(),
            e.pcm_frames_per_codec_frame(),
            e.max_output_bytes(),
            e.bitrate_kbps(),
            e.abr_active(),
            e.bitrate_capped(),
            e.details()
        ),
        Err(e) => tracing::debug!("codec: creating the {kind} encoder failed: {e}"),
    }
    encoder
}

fn create_inner(kind: CodecKind, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
    match kind {
        CodecKind::Sbc => Ok(Box::new(sbc::SbcEncoder::new(config)?)),
        CodecKind::SbcXq => Ok(Box::new(sbc::SbcEncoder::new_xq(config)?)),
        CodecKind::FastStream => Ok(Box::new(sbc::FastStreamEncoder::new(config)?)),
        #[cfg(feature = "aac")]
        CodecKind::Aac => Ok(Box::new(aac::AacEncoder::new(config)?)),
        #[cfg(feature = "aptx")]
        CodecKind::Aptx | CodecKind::AptxHd | CodecKind::AptxLl => Ok(Box::new(aptx::AptxEncoder::new(kind, config)?)),
        #[cfg(feature = "ldac")]
        CodecKind::Ldac => Ok(Box::new(ldac::LdacEncoder::new(config)?)),
        #[cfg(feature = "lhdcv5")]
        CodecKind::LhdcV5 => Ok(Box::new(lhdcv5::LhdcV5Encoder::new(config)?)),
        #[cfg(feature = "opus")]
        CodecKind::Opus | CodecKind::Opus05 => Ok(Box::new(opus::OpusEncoder::new(kind, config)?)),
        #[cfg(feature = "aptx-adaptive")]
        CodecKind::AptxAdaptive => Ok(Box::new(aptx_adaptive::AptxAdaptiveEncoder::new(config)?)),
        #[cfg(feature = "ssc")]
        CodecKind::Ssc => Ok(Box::new(ssc::SscEncoder::new(config)?)),
        #[allow(unreachable_patterns)]
        _ => Err(EncoderError::NotAvailable(kind)),
    }
}
