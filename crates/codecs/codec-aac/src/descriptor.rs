//! AAC's descriptor: its negotiation and its encoder, for crate codec's
//! registry

use codec_api::{Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Negotiate, Quality, RemoteCaps};

use crate::AacEncoder;

#[derive(Debug)]
pub struct AacCodec;

pub static AAC: AacCodec = AacCodec;

impl Negotiate for AacCodec {
    fn kind(&self) -> CodecKind {
        CodecKind::Aac
    }

    /// 44.1 or 48 kHz as the sink lists them
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        remote.pick_aac_sample_rate(preferred)
    }
}

impl Codec for AacCodec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(AacEncoder::new(config)?))
    }
}
