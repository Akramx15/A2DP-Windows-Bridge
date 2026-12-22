//! A2DP codecs for BlueCaster: the registry.
//!
//! - [`create`]: builds the encoder for a [`CodecKind`], the one place that
//!   lists the codec family crates. A codec whose feature is off is not
//!   built in, and [`create`] answers [`EncoderError::NotAvailable`].
//! - [`Encoder`] and its types: crate codec-api, re-exported.
//! - [`sbc`]: the SBC encoder, ported from Bluedroid to Rust (bit-exact),
//!   always built in; [`g722`] for ASHA, always built in too.
//! - LDAC, aptX family, AAC, LHDC V5, Opus (Android's and PipeWire's Opus
//!   05), SSC: safe wrappers of the C encoders
//!   (crates `*-sys`), behind cargo features.
//! - [`aptx_adaptive`]: aptX Adaptive, a pure-Rust encoder (crate
//!   `aptx-adaptive`), behind a cargo feature too.
//! - [`caps`]: codec information of the local stream endpoints, parsing of
//!   the remote's capabilities, the configuration sent with
//!   SET_CONFIGURATION, and the codec choice (Auto).
//!
//! Each codec family is its own crate (codec-sbc, codec-aac, ...) and is
//! re-exported here at its old path (`codec::aac`, ...). No encoder code may
//! be added here: a codec goes into its own crate with its encoder and its
//! packet rules ([`PacketRules`], which its encoder hands out with
//! [`Encoder::packet_rules`]), gets a feature here and an arm in [`create`].
//! The packetizer in crate pipeline follows those rules and knows no codec.

#![forbid(unsafe_code)]

pub use codec_g722 as g722;
pub use codec_sbc as sbc;

#[cfg(feature = "aac")]
pub use codec_aac as aac;
#[cfg(feature = "aptx")]
pub use codec_aptx as aptx;
#[cfg(feature = "aptx-adaptive")]
pub use codec_aptx_adaptive as aptx_adaptive;
#[cfg(feature = "lc3")]
pub use codec_lc3 as lc3;
#[cfg(feature = "ldac")]
pub use codec_ldac as ldac;
#[cfg(feature = "lhdcv5")]
pub use codec_lhdcv5 as lhdcv5;
#[cfg(feature = "opus")]
pub use codec_opus as opus;
#[cfg(feature = "ssc")]
pub use codec_ssc as ssc;

pub use a2dp_caps::{AutoOrder, CodecKind, Quality, caps, dev};
pub use codec_api::{
    Encoded, Encoder, EncoderConfig, EncoderDetails, EncoderError, PacketLayout, PacketRules, PacketState,
    PayloadLimits, Pcm, PcmFormat, PeerParams, abr, packet,
};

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
