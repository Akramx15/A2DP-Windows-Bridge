//! The error of the device functions and of a capture (audio-capture
//! re-exports it as `audio_capture::CaptureError`).

/// Per-process loopback (AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK).
/// Microsoft documents build 20348, but it works from Windows 10 2004
/// (build 19041), which covers 20H2-22H2 (19042-19045). OBS's Application
/// Audio Capture uses the same threshold.
pub const APP_CAPTURE_MIN_BUILD: u32 = 19041;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("no audio output device")]
    NoDevice,
    #[error("audio output device not found: {0}")]
    DeviceNotFound(String),
    #[error("application capture needs Windows 10 2004 (build {APP_CAPTURE_MIN_BUILD}) or later; this is build {0}")]
    UnsupportedBuild(u32),
    #[error("process {0} is not running")]
    ProcessNotFound(u32),
    #[error("activating the audio client failed: HRESULT 0x{hresult:08x} ({message})")]
    Activation { hresult: u32, message: String },
    #[error("unsupported audio format: {0}")]
    UnsupportedFormat(String),
    #[error("{context} failed: HRESULT 0x{hresult:08x} ({message})")]
    Windows { context: &'static str, hresult: u32, message: String },
    #[error("{context} failed: {message}")]
    Wasapi { context: &'static str, message: String },
    #[error("{0} timed out")]
    Timeout(&'static str),
    #[error("cannot start the capture thread: {0}")]
    Thread(String),
    #[error("the capture thread stopped unexpectedly")]
    ThreadGone,
    /// A test signal whose text does not parse
    #[error("test signal: {0}")]
    Signal(String),
    /// The capture agent failed (it did not start, answer or stay)
    #[error("capture agent: {0}")]
    Agent(String),
    /// An error the capture agent's source reported, as its text
    #[error("{message}")]
    Remote { hresult: Option<u32>, message: String },
}

const AUDCLNT_E_DEVICE_IN_USE: u32 = 0x8889_000A;

impl CaptureError {
    /// The Windows error code behind this error, if there is one
    pub fn hresult(&self) -> Option<u32> {
        match self {
            CaptureError::Activation { hresult, .. } | CaptureError::Windows { hresult, .. } => Some(*hresult),
            CaptureError::Remote { hresult, .. } => *hresult,
            _ => None,
        }
    }

    /// Another app plays to the device in exclusive mode
    /// (AUDCLNT_E_DEVICE_IN_USE). That audio bypasses Windows' mixer, so no
    /// loopback capture can record it.
    pub fn in_exclusive_use(&self) -> bool {
        self.hresult() == Some(AUDCLNT_E_DEVICE_IN_USE)
    }

    #[doc(hidden)]
    pub fn windows(context: &'static str, code: i32, message: String) -> CaptureError {
        CaptureError::Windows { context, hresult: code as u32, message }
    }

    #[doc(hidden)]
    pub fn from_wasapi(context: &'static str, e: wasapi::WasapiError) -> CaptureError {
        match e {
            wasapi::WasapiError::Windows(w) => Self::windows(context, w.code().0, w.message()),
            other => CaptureError::Wasapi { context, message: other.to_string() },
        }
    }

    #[doc(hidden)]
    pub fn activation(e: &wasapi::WasapiError) -> CaptureError {
        match e {
            wasapi::WasapiError::Windows(w) => {
                CaptureError::Activation { hresult: w.code().0 as u32, message: w.message() }
            }
            other => CaptureError::Activation { hresult: 0, message: other.to_string() },
        }
    }
}
