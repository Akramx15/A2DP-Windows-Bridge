//! LHDC V5's descriptor: its negotiation and its encoder, for crate codec's
//! registry

use codec_api::{Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Negotiate, Quality, RemoteCaps};

use crate::LhdcV5Encoder;

#[derive(Debug)]
pub struct LhdcV5Codec;

pub static LHDCV5: LhdcV5Codec = LhdcV5Codec;

impl Negotiate for LhdcV5Codec {
    fn kind(&self) -> CodecKind {
        CodecKind::LhdcV5
    }

    /// 44.1 / 48 / 96 / 192 kHz as the sink lists them, preferring the rate
    /// asked for
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        remote.pick_lhdcv5_sample_rate(preferred)
    }

    /// 24-bit when the sink lists it, unless 16-bit is wanted
    fn bits(&self, remote: &RemoteCaps, _sample_rate: u32, want_16: bool) -> u8 {
        if !want_16 && remote.lhdcv5_24bit() { 24 } else { 16 }
    }

    fn abr_capable(&self) -> bool {
        true
    }
}

impl Codec for LhdcV5Codec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(LhdcV5Encoder::new(config)?))
    }
}
