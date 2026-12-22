//! aptX Adaptive's descriptor: its negotiation and its encoder, for crate
//! codec's registry

use codec_api::{Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Negotiate, Quality, RemoteCaps};

use crate::AptxAdaptiveEncoder;

#[derive(Debug)]
pub struct AptxAdaptiveCodec;

pub static APTX_ADAPTIVE: AptxAdaptiveCodec = AptxAdaptiveCodec;

impl Negotiate for AptxAdaptiveCodec {
    fn kind(&self) -> CodecKind {
        CodecKind::AptxAdaptive
    }

    /// 48 kHz; 96 kHz when asked for in high quality and an R2 sink lists
    /// it
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, quality: Quality) -> u32 {
        remote.pick_aptxad_sample_rate(preferred, quality.for_codec(CodecKind::AptxAdaptive))
    }

    /// Always 24-bit
    fn bits(&self, _remote: &RemoteCaps, _sample_rate: u32, _want_16: bool) -> u8 {
        24
    }

    fn abr_capable(&self) -> bool {
        true
    }
}

impl Codec for AptxAdaptiveCodec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(AptxAdaptiveEncoder::new(config)?))
    }
}
