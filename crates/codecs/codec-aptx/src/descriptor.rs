//! The descriptors of aptX, aptX HD and aptX Low Latency: their negotiation
//! and their encoders, for crate codec's registry

#[cfg(feature = "encoder")]
use codec_api::{Codec, Encoder, EncoderConfig, EncoderError};
use codec_api::{CodecKind, Negotiate, Quality, RemoteCaps};

#[cfg(feature = "encoder")]
use crate::AptxEncoder;

/// One of the codecs on libopenaptx
#[derive(Debug)]
pub struct AptxFamily(CodecKind);

pub static APTX: AptxFamily = AptxFamily(CodecKind::Aptx);
pub static APTX_HD: AptxFamily = AptxFamily(CodecKind::AptxHd);
pub static APTX_LL: AptxFamily = AptxFamily(CodecKind::AptxLl);

impl Negotiate for AptxFamily {
    fn kind(&self) -> CodecKind {
        self.0
    }

    /// 44.1 or 48 kHz as the sink lists them
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        remote.pick_aptx_sample_rate(self.0, preferred)
    }

    /// aptX HD carries 24-bit unless 16-bit is wanted; aptX and aptX LL
    /// 16-bit
    fn bits(&self, _remote: &RemoteCaps, _sample_rate: u32, want_16: bool) -> u8 {
        if self.0 == CodecKind::AptxHd && !want_16 { 24 } else { 16 }
    }
}

#[cfg(feature = "encoder")]
impl Codec for AptxFamily {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(AptxEncoder::new(self.0, config)?))
    }
}
