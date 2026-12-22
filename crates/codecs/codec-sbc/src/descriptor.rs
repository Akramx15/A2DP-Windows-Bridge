//! The descriptors of SBC, SBC XQ and FastStream: their negotiation and
//! their encoders, for crate codec's registry

use codec_api::{Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Negotiate, Quality, RemoteCaps};

use crate::{FastStreamEncoder, SbcEncoder};

/// One of the codecs on the SBC frame encoder
#[derive(Debug)]
pub struct SbcFamily(CodecKind);

pub static SBC: SbcFamily = SbcFamily(CodecKind::Sbc);
pub static SBC_XQ: SbcFamily = SbcFamily(CodecKind::SbcXq);
pub static FASTSTREAM: SbcFamily = SbcFamily(CodecKind::FastStream);

impl Negotiate for SbcFamily {
    fn kind(&self) -> CodecKind {
        self.0
    }

    /// SBC and SBC XQ: 44.1 kHz when preferred, else 48 kHz. FastStream:
    /// 44.1 or 48 kHz as the sink lists them.
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        match self.0 {
            CodecKind::FastStream => remote.pick_faststream_sample_rate(preferred),
            _ if preferred != 44100 => 48000,
            _ => preferred,
        }
    }
}

impl Codec for SbcFamily {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(match self.0 {
            CodecKind::SbcXq => Box::new(SbcEncoder::new_xq(config)?),
            CodecKind::FastStream => Box::new(FastStreamEncoder::new(config)?),
            _ => Box::new(SbcEncoder::new(config)?),
        })
    }
}
