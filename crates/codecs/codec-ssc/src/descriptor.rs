//! SSC's descriptor: its negotiation and its encoder, for crate codec's
//! registry

use a2dp_caps::caps::{ConfigError, ConfigRequest, LocalEndpoint};
use codec_api::{Accept, CodecKind, Listed, Negotiate, Offer, Quality, Remote, Setup};
#[cfg(feature = "encoder")]
use codec_api::{Asks, Codec, Encoder, EncoderConfig, EncoderError, PeerParams, StreamAsk};

use crate::a2dp;

#[cfg(feature = "encoder")]
use crate::SscEncoder;

#[derive(Debug)]
pub struct SscCodec;

pub static SSC: SscCodec = SscCodec;

impl Negotiate for SscCodec {
    fn kind(&self) -> CodecKind {
        CodecKind::Ssc
    }

    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::local_endpoint())
    }

    fn sink_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::sink_endpoint())
    }

    fn accept(&self, offer: &Offer) -> Accept {
        a2dp::accept(offer)
    }

    fn widen(&self, offer: &mut Offer) {
        a2dp::widen(offer);
    }

    fn listed(&self, offer: &Offer) -> Listed {
        a2dp::listed(offer)
    }

    /// The rate when the sink lists a mode at it, else 48, 44.1 or 96 kHz
    fn pick_rate(&self, remote: &dyn Remote, preferred: u32, _quality: Quality) -> u32 {
        a2dp::pick_rate(remote.offer(CodecKind::Ssc), preferred)
    }

    /// By the mode: 24-bit at 96 kHz, 16-bit at 44.1 kHz, at 48 kHz 24-bit
    /// (HiFi) where listed unless 16-bit is wanted and listed too
    fn bits(&self, remote: &dyn Remote, sample_rate: u32, want_16: bool) -> u8 {
        a2dp::bits(remote.offer(CodecKind::Ssc), sample_rate, want_16)
    }

    fn configure(&self, offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        a2dp::configure(offer, setup)
    }

    fn abr_capable(&self) -> bool {
        true
    }
}

#[cfg(feature = "encoder")]
impl Codec for SscCodec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(SscEncoder::new(config)?))
    }

    /// The unlimited-bit-rate flag, as the configuration has it
    fn peer(
        &self,
        remote: &dyn Remote,
        _ask: &StreamAsk,
        _channels: u32,
        _asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        peer.ssc_unlimited = a2dp::unlimited(remote.offer(CodecKind::Ssc));
        Vec::new()
    }
}
