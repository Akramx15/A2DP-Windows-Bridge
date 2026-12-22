//! Windows audio devices around the capture and the render: the render and
//! capture device lists (with v1's virtual device heuristic), the default
//! device and switching it, the mix rate and format, the endpoint volume
//! primitives of volume sync, which apps record from a microphone, and the
//! per-app volume of Windows' volume mixer ([`mixer_apps`]).
//!
//! The crate moved out of audio-capture, which re-exports it at the old
//! paths (`audio_capture::render_devices`, ...), together with the error
//! type both use ([`CaptureError`]); the log lines keep audio-capture's
//! targets. Only device control belongs here: no capture or render
//! streams, nothing from the Bluetooth side or the app's settings, and no
//! unsafe code (Win32 goes through win-sys).

#![forbid(unsafe_code)]

mod devices;
mod error;
mod mixer;

pub use devices::{
    DeviceInfo, EndpointVolume, MixFormat, capture_devices, default_capture_device, default_render_device,
    mic_capture_active, mic_recorders, mix_format, mix_rate, paired_capture_device, render_devices,
    set_default_capture_device, set_default_render_device,
};
pub use error::{APP_CAPTURE_MIN_BUILD, CaptureError};
pub use mixer::{MixerApp, SYSTEM_SOUNDS, mixer_apps, set_mixer_app};
