//! LDAC's descriptor: its negotiation and its encoder, for crate codec's
//! registry

#[cfg(feature = "encoder")]
use codec_api::{Codec, Encoder, EncoderConfig, EncoderError, RateSteps};
use codec_api::{CodecKind, Negotiate, Quality, RemoteCaps};

#[cfg(feature = "encoder")]
use crate::LdacEncoder;

/// LDAC's quality modes, as a bit rate test steps them (kbps)
#[cfg(feature = "encoder")]
const RATE_STEPS: [(u32, Quality); 3] = [(330, Quality::Mobile), (660, Quality::Standard), (990, Quality::High)];

#[derive(Debug)]
pub struct LdacCodec;

pub static LDAC: LdacCodec = LdacCodec;

impl Negotiate for LdacCodec {
    fn kind(&self) -> CodecKind {
        CodecKind::Ldac
    }

    /// The rate when the sink lists it, else the highest listed below it,
    /// else the lowest above it
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        remote.pick_ldac_sample_rate(preferred)
    }

    /// 24-bit unless 16-bit is wanted
    fn bits(&self, _remote: &RemoteCaps, _sample_rate: u32, want_16: bool) -> u8 {
        if want_16 { 16 } else { 24 }
    }

    fn abr_capable(&self) -> bool {
        true
    }
}

#[cfg(feature = "encoder")]
impl Codec for LdacCodec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(LdacEncoder::new(config)?))
    }

    fn rate_steps(&self, _config: &EncoderConfig) -> Option<RateSteps> {
        Some(RateSteps::Qualities(&RATE_STEPS))
    }
}
