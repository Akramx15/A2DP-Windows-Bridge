//! Audio into Windows (docs/headset-mic-dev.md, "Voice audio plumbing").
//!
//! - [`Renderer`] / [`PcmProducer`]: the microphone audio from the headphones
//!   goes to a Windows render endpoint (a virtual cable), mono 16-bit at the
//!   voice rate, WASAPI shared mode with Windows converting.
//! - [`WavSink`]: the microphone into a WAV file instead (developer CLI,
//!   emulator tests).
//! - [`StereoRenderer`]: the same render for stereo music (the A2DP sink
//!   tool, developer mode).
//! - [`SignalPlayer`]: a measurement signal on a second output.
//! - [`MicTap`]: the microphone test's level, recording and playback.
//! - [`MicDsp`]: the microphone's gain, noise suppression, noise gate
//!   and limiter, run where the queue is read (the render thread, the WAV
//!   writer; [`PcmProducer::set_processing`]), before the tap.
//! - [`drift`]: the queue between two clocks that the renderers and
//!   voice-link's uplink read through.
//!
//! The crate moved out of voice-link, which re-exports it at the old paths;
//! the log lines keep voice-link's targets. A renderer or source can be
//! added here without touching the profiles, so nothing from a profile or
//! the Bluetooth stack may be added: no Bluetooth types, no voice codecs, no
//! dependency on a crate in crates/profiles or crates/stack, and no unsafe
//! code (Win32 goes through win-sys).

#![forbid(unsafe_code)]

pub mod drift;
mod process;
mod render;
mod signal_out;
mod tap;
mod wav;

pub use process::{MicDsp, MicSettings};
pub use render::{
    PcmConsumer, PcmCopy, PcmProducer, RenderError, RenderStats, Renderer, StereoFrame, StereoProducer, StereoRenderer,
    pcm_channel,
};
pub use signal_out::SignalPlayer;
pub use tap::MicTap;
pub use wav::WavSink;

/// How often the parts log their debug summary
pub(crate) const SUMMARY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);
