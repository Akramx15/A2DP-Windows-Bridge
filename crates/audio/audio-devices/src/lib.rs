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
//!
//! Each system has its own `devices` and `mixer` module with the same
//! functions, in `src/windows/` and `src/portable/` (every other system). The
//! portable ones reach no device: empty lists, and
//! [`CaptureError::Unsupported`].

#![forbid(unsafe_code)]
// The code around the devices is shared; only a device backend calls some of
// it, and so far only Windows has one. A system that gets one leaves this.
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg_attr(windows, path = "windows/devices.rs")]
#[cfg_attr(not(windows), path = "portable/devices.rs")]
mod devices;
mod error;
mod info;
#[cfg_attr(windows, path = "windows/mixer.rs")]
#[cfg_attr(not(windows), path = "portable/mixer.rs")]
mod mixer;
mod mixer_app;
#[cfg(windows)]
#[path = "windows/wasapi_error.rs"]
mod wasapi_error;

pub use devices::{
    EndpointVolume, capture_devices, default_capture_device, default_render_device, mic_capture_active, mic_recorders,
    mix_format, mix_rate, paired_capture_device, render_devices, set_default_capture_device, set_default_render_device,
};
#[cfg(windows)]
pub use error::APP_CAPTURE_MIN_BUILD;
pub use error::CaptureError;
#[cfg(not(windows))]
pub use info::EndpointRole;
pub use info::{DeviceInfo, MixFormat};
pub use mixer::{mixer_apps, set_mixer_app};
pub use mixer_app::{MixerApp, SYSTEM_SOUNDS};
#[cfg(windows)]
pub use win_sys::audio_policy::EndpointRole;
