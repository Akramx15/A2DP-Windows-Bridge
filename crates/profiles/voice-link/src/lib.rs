//! Headset microphone audio (docs/headset-mic-dev.md, "Voice audio plumbing").
//!
//! - [`Renderer`] / [`PcmProducer`]: the microphone audio from the headphones
//!   goes to a Windows render endpoint (a virtual cable), mono 16-bit at the
//!   voice rate, WASAPI shared mode with Windows converting. The renderers,
//!   the WAV writer, the tap and the processing live in `audio-render`; the
//!   re-exports here keep the old paths.
//! - [`UplinkSink`] / [`UplinkConsumer`]: a capture (an [`audio_capture::Sink`])
//!   reduced to mono 16-bit at the voice rate, for the headphones.
//! - [`VoiceEncoder`] / [`VoiceDecoder`]: the HFP voice codecs (CVSD, mSBC,
//!   LC3-SWB) between PCM and SCO payload bytes, with H2 framing ([`h2`]) and
//!   packet loss concealment.
//! - [`WavSink`]: the microphone into a WAV file instead (developer CLI,
//!   emulator tests).
//! - [`StereoRenderer`]: the same render for stereo music (the A2DP sink
//!   tool, developer mode).
//! - [`MicTap`]: the microphone test's level, recording and playback.
//! - [`MicDsp`]: the microphone's gain, noise suppression, noise gate
//!   and limiter, run where the queue is read (the render thread, the WAV
//!   writer; [`PcmProducer::set_processing`]), before the tap.
//!
//! The codec primitives are in `sbc-voice-sys` (mSBC, CVSD PLC) and `lc3-sys`;
//! this crate itself has no `unsafe`.

#![forbid(unsafe_code)]

pub use audio_render::{
    MicDsp, MicSettings, MicTap, PcmConsumer, PcmCopy, PcmProducer, RenderError, RenderStats, Renderer, SignalPlayer,
    StereoFrame, StereoProducer, StereoRenderer, WavSink, pcm_channel,
};

mod codec;
pub mod h2;
mod resample;
mod uplink;

pub use codec::{DecoderStats, EncoderStats, FirstSound, VoiceCodec, VoiceDecoder, VoiceEncoder, set_decoded_tap};
pub use uplink::{UplinkConsumer, UplinkSink, UplinkStats, Watch};

/// How often the parts log their debug summary
pub(crate) const SUMMARY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);
