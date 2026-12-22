//! The descriptors of Opus and Opus 05: their negotiation and their
//! encoders, for crate codec's registry

use codec_api::{Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Negotiate, Quality, RemoteCaps};

use crate::OpusEncoder;

/// Android's Opus or PipeWire's Opus 05
#[derive(Debug)]
pub struct OpusFamily(CodecKind);

pub static OPUS: OpusFamily = OpusFamily(CodecKind::Opus);
pub static OPUS05: OpusFamily = OpusFamily(CodecKind::Opus05);

impl Negotiate for OpusFamily {
    fn kind(&self) -> CodecKind {
        self.0
    }

    /// 48 kHz only
    fn pick_rate(&self, _remote: &RemoteCaps, _preferred: u32, _quality: Quality) -> u32 {
        48000
    }
}

impl Codec for OpusFamily {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(OpusEncoder::new(self.0, config)?))
    }
}
