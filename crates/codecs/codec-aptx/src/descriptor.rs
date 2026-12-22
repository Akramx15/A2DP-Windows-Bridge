//! The descriptors of aptX, aptX HD and aptX Low Latency: their negotiation
//! and their encoders, for crate codec's registry

use a2dp_caps::caps::{ConfigError, ConfigRequest, LocalEndpoint};
use codec_api::{Accept, CodecKind, Listed, Negotiate, Offer, Quality, Remote, Setup};
#[cfg(feature = "encoder")]
use codec_api::{Codec, Encoder, EncoderConfig, EncoderError};

use crate::a2dp;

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

    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::local_endpoint(self.0))
    }

    fn sink_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::sink_endpoint(self.0))
    }

    fn accept(&self, offer: &Offer) -> Accept {
        a2dp::accept(offer)
    }

    fn prefer(&self, _held: &Offer, _new: &Offer) -> bool {
        a2dp::prefer(self.0)
    }

    fn widen(&self, offer: &mut Offer) {
        a2dp::widen(offer);
    }

    fn listed(&self, offer: &Offer) -> Listed {
        a2dp::listed(offer)
    }

    /// 44.1 or 48 kHz as the sink lists them
    fn pick_rate(&self, remote: &dyn Remote, preferred: u32, _quality: Quality) -> u32 {
        a2dp::pick_rate(self.0, remote.offer(self.0), preferred)
    }

    /// aptX HD carries 24-bit unless 16-bit is wanted; aptX and aptX LL
    /// 16-bit
    fn bits(&self, _remote: &dyn Remote, _sample_rate: u32, want_16: bool) -> u8 {
        if self.0 == CodecKind::AptxHd && !want_16 { 24 } else { 16 }
    }

    fn configure(&self, offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        a2dp::configure(self.0, offer, setup)
    }
}

#[cfg(feature = "encoder")]
impl Codec for AptxFamily {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(AptxEncoder::new(self.0, config)?))
    }
}
