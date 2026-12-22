//! The audio path of a session that captures at the rate its encoder needs:
//! the source opened at that rate, the encode thread behind it, and the
//! order they start and stop in ([`CapturePath`]). The LE Audio streams,
//! the broadcasts and the hearing aids use it.
//!
//! Nobody opens the source again while such a session runs. The A2DP
//! session does that ([`audio_capture::supervise`]), restarts its pipeline
//! on a new format and falls back to another source, so it is not one of
//! these.

use audio_capture::{Capture, CaptureOptions, Format, Running, Sink, Source};
use pipeline::CaptureInput;
use pipeline::asha::AshaPipeline;
use pipeline::le::LePipeline;

use crate::stream::SourceRequest;

/// The encode thread at the end of a [`CapturePath`]
pub(crate) trait EncodeThread {
    /// Ends it and waits for that
    fn stop(self);
}

impl EncodeThread for LePipeline {
    fn stop(self) {
        LePipeline::stop(self);
    }
}

impl EncodeThread for AshaPipeline {
    fn stop(self) {
        AshaPipeline::stop(self);
    }
}

/// The capture's end of the encode thread's ring
struct InputSink(CaptureInput);

impl Sink for InputSink {
    fn audio(&mut self, data: &[u8], _frames: usize, _format: Format) {
        self.0.push(data);
    }

    fn silence(&mut self, frames: usize, _format: Format) {
        self.0.push_silence(frames);
    }

    fn discontinuity(&mut self, lost_frames: Option<u64>) {
        self.0.discontinuity(lost_frames);
    }
}

/// The capture source for `source` (application capture is not
/// supported with LE Audio: error.le_audio_capture before this)
fn capture_source(source: &SourceRequest) -> Result<Source, String> {
    match source {
        SourceRequest::TestTone => Ok(crate::measure::tone_source()),
        SourceRequest::Received => Ok(Source::Received),
        SourceRequest::PcLink => Ok(Source::PcLink),
        SourceRequest::SystemLoopback => Ok(Source::SystemLoopback),
        SourceRequest::VirtualDevice { id, .. } if !id.is_empty() => Ok(Source::RenderDevice { id: id.clone() }),
        SourceRequest::VirtualDevice { .. } => Err("no virtual device selected".into()),
        SourceRequest::OutputDevice { id, .. } if !id.is_empty() => Ok(Source::RenderDevice { id: id.clone() }),
        SourceRequest::OutputDevice { .. } => Err("no output device selected".into()),
        SourceRequest::InputDevice { id, .. } if !id.is_empty() => Ok(Source::CaptureDevice { id: id.clone() }),
        SourceRequest::InputDevice { .. } => Err("no recording device selected".into()),
        SourceRequest::Application { .. } => Err("application capture is not supported with LE Audio".into()),
    }
}

/// A capture running into its encode thread; both end when it is dropped
pub(crate) struct CapturePath<P: EncodeThread> {
    capture: Option<Running>,
    pipeline: Option<P>,
    format: Format,
    channel_mask: u32,
}

impl<P: EncodeThread> CapturePath<P> {
    /// Opens `source` at `rate` (WASAPI converts to it), starts the encode
    /// thread for the format and speakers (dwChannelMask) it delivers with
    /// `encode`, then the capture into it
    pub fn start(
        source: &SourceRequest,
        rate: u32,
        encode: impl FnOnce(Format, u32) -> Result<(P, CaptureInput), String>,
    ) -> Result<CapturePath<P>, String> {
        let options = CaptureOptions {
            preferred_rate: Some(rate),
            fill_silence: !matches!(source, SourceRequest::TestTone),
            raw: false,
            silence_behind: codec::dev::overrides().silence_behind,
            low_latency: codec::dev::overrides().low_latency_capture,
        };
        let capture = Capture::open(&capture_source(source)?, &options).map_err(|e| e.to_string())?;
        let (format, channel_mask) = (capture.format(), capture.channel_mask());
        let (pipeline, input) = encode(format, channel_mask)?;
        match capture.start(Box::new(InputSink(input))) {
            Ok(r) => Ok(CapturePath { capture: Some(r), pipeline: Some(pipeline), format, channel_mask }),
            Err(e) => {
                pipeline.stop();
                Err(e.to_string())
            }
        }
    }

    /// The captured format
    pub fn format(&self) -> Format {
        self.format
    }

    /// The captured speakers (dwChannelMask)
    pub fn channel_mask(&self) -> u32 {
        self.channel_mask
    }

    /// The capture; None once stopped
    pub fn running(&self) -> Option<&Running> {
        self.capture.as_ref()
    }

    /// The encode thread; None once stopped
    pub fn pipeline(&self) -> Option<&P> {
        self.pipeline.as_ref()
    }

    /// Producer first, then the encode thread
    pub fn stop(&mut self) {
        if let Some(c) = self.capture.take() {
            c.stop();
        }
        if let Some(p) = self.pipeline.take() {
            p.stop();
        }
    }
}

impl<P: EncodeThread> Drop for CapturePath<P> {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_capture_has_no_le_source() {
        assert!(capture_source(&SourceRequest::Application { exe: "x.exe".into() }).is_err());
        assert!(
            capture_source(&SourceRequest::VirtualDevice {
                id: String::new(),
                name: String::new(),
                auto_switch: false
            })
            .is_err()
        );
        assert!(matches!(capture_source(&SourceRequest::TestTone), Ok(Source::TestTone)));
        assert_eq!(
            capture_source(&SourceRequest::OutputDevice {
                id: "{speakers}".into(),
                name: String::new(),
                auto_switch: true,
            })
            .unwrap(),
            Source::RenderDevice { id: "{speakers}".into() }
        );
    }
}
