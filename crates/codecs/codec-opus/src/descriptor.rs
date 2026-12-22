//! The descriptors of Opus and Opus 05: their negotiation and their
//! encoders, for crate codec's registry

use a2dp_caps::caps::{ConfigError, ConfigRequest, LocalEndpoint};
#[cfg(feature = "encoder")]
use a2dp_caps::dev::OPUS_KBPS;
use codec_api::{Accept, CodecKind, Listed, Negotiate, Offer, Quality, Remote, Setup};
#[cfg(feature = "encoder")]
use codec_api::{Asks, Codec, Encoder, EncoderConfig, EncoderError, PeerParams, RateSteps, StreamAsk};

use crate::a2dp;

#[cfg(feature = "encoder")]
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

    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::local_endpoint(self.0))
    }

    fn sink_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::sink_endpoint(self.0))
    }

    fn accept(&self, offer: &Offer) -> Accept {
        a2dp::accept(self.0, offer)
    }

    fn prefer(&self, held: &Offer, new: &Offer) -> bool {
        a2dp::prefer(self.0, held, new)
    }

    fn widen(&self, offer: &mut Offer) {
        a2dp::widen(self.0, offer);
    }

    fn listed(&self, _offer: &Offer) -> Listed {
        a2dp::listed()
    }

    /// 48 kHz only
    fn pick_rate(&self, _remote: &dyn Remote, _preferred: u32, _quality: Quality) -> u32 {
        48000
    }

    fn configure(&self, offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        a2dp::configure(self.0, offer, setup)
    }
}

#[cfg(feature = "encoder")]
impl Codec for OpusFamily {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(OpusEncoder::new(self.0, config)?))
    }

    /// The frame duration, the channels on the wire and (Opus 05) the bit
    /// rate limit, as configured
    fn peer(
        &self,
        remote: &dyn Remote,
        _ask: &StreamAsk,
        channels: u32,
        _asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        (peer.opus_frame_ms, peer.opus_channels, peer.opus_max_bitrate) =
            a2dp::params(self.0, remote.offer(self.0), channels);
        Vec::new()
    }

    /// Opus 05: the sink's bit rate limit
    fn sink_max_listed(&self, peer: &PeerParams) -> bool {
        self.0 == CodecKind::Opus05 && peer.opus_max_bitrate != 0
    }

    /// A set bit rate: one frame per packet, so the payload caps it (and
    /// Opus 05's configured limit)
    fn rate_steps(&self, c: &EncoderConfig) -> Option<RateSteps> {
        let frame_ms = if c.peer.opus_frame_ms == 0 { 20 } else { u32::from(c.peer.opus_frame_ms) };
        let payload = u32::from(c.mtu).saturating_sub(1) * 8 / frame_ms;
        let mut hi = (*OPUS_KBPS.end()).min(payload);
        if self.0 == CodecKind::Opus05 && c.peer.opus_max_bitrate > 0 {
            hi = hi.min(c.peer.opus_max_bitrate / 1000);
        }
        let lo = *OPUS_KBPS.start();
        Some(RateSteps::Kbps { range: lo..=hi.max(lo), marks: &[96, 128, 192, 256, 320] })
    }
}
