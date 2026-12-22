//! LDAC's descriptor: its negotiation and its encoder, for crate codec's
//! registry

use a2dp_caps::caps::{ConfigError, ConfigRequest, LocalEndpoint};
#[cfg(feature = "encoder")]
use codec_api::{Codec, Encoder, EncoderConfig, EncoderError, RateSteps};
use codec_api::{CodecKind, Listed, Negotiate, Offer, Quality, Remote, Setup};

use crate::a2dp;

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

    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::local_endpoint())
    }

    /// The last SEP listed
    fn prefer(&self, _held: &Offer, _new: &Offer) -> bool {
        true
    }

    fn widen(&self, offer: &mut Offer) {
        a2dp::widen(offer);
    }

    fn listed(&self, offer: &Offer) -> Listed {
        a2dp::listed(offer)
    }

    /// The rate when the sink lists it, else the highest listed below it,
    /// else the lowest above it
    fn pick_rate(&self, remote: &dyn Remote, preferred: u32, _quality: Quality) -> u32 {
        a2dp::pick_rate(remote.offer(CodecKind::Ldac), preferred)
    }

    fn configure(&self, _offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        Ok(ConfigRequest::Vendor(a2dp::configure(setup)))
    }

    /// 24-bit unless 16-bit is wanted
    fn bits(&self, _remote: &dyn Remote, _sample_rate: u32, want_16: bool) -> u8 {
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
