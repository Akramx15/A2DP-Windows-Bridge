//! LHDC V5's descriptor: its negotiation and its encoder, for crate codec's
//! registry

use a2dp_caps::caps::{ConfigError, ConfigRequest, LocalEndpoint};
use codec_api::{Accept, Asks, CodecKind, Listed, Negotiate, Offer, Quality, Remote, Setup, StreamAsk};

use crate::a2dp;
#[cfg(feature = "encoder")]
use codec_api::{Codec, Encoder, EncoderConfig, EncoderError, PeerParams, RateSteps};

#[cfg(feature = "encoder")]
use crate::{LhdcV5Encoder, set_kbps_frames_per_packet, set_kbps_range};

#[derive(Debug)]
pub struct LhdcV5Codec;

pub static LHDCV5: LhdcV5Codec = LhdcV5Codec;

impl Negotiate for LhdcV5Codec {
    fn kind(&self) -> CodecKind {
        CodecKind::LhdcV5
    }

    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        Some(a2dp::local_endpoint())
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

    /// 44.1 / 48 / 96 / 192 kHz as the sink lists them, preferring the rate
    /// asked for
    fn pick_rate(&self, remote: &dyn Remote, preferred: u32, _quality: Quality) -> u32 {
        a2dp::pick_rate(remote.offer(CodecKind::LhdcV5), preferred)
    }

    /// 24-bit when the sink lists it, unless 16-bit is wanted
    fn bits(&self, remote: &dyn Remote, _sample_rate: u32, want_16: bool) -> u8 {
        if !want_16 && a2dp::lists_24bit(remote.offer(CodecKind::LhdcV5)) { 24 } else { 16 }
    }

    fn configure(&self, offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        a2dp::configure(offer, setup)
    }

    fn abr_capable(&self) -> bool {
        true
    }

    /// Low latency (P9[6]), the card's setting (issue #543)
    fn asks(&self, ask: &StreamAsk, _remote: &dyn Remote) -> Asks {
        Asks { lhdcv5_low_latency: ask.wanted.lhdcv5_low_latency, ..Asks::default() }
    }
}

#[cfg(feature = "encoder")]
impl Codec for LhdcV5Codec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(LhdcV5Encoder::new(config)?))
    }

    /// Low latency when asked for and listed, as the SET_CONFIGURATION
    /// took it
    fn peer(
        &self,
        remote: &dyn Remote,
        _ask: &StreamAsk,
        _channels: u32,
        asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        peer.lhdcv5_low_latency = a2dp::low_latency(remote.offer(CodecKind::LhdcV5), asks);
        Vec::new()
    }

    /// The sink lists a largest bit rate (P7[5:4])
    fn sink_max_listed(&self, peer: &PeerParams) -> bool {
        peer.lhdcv5_bitrate_limits & 0x30 != 0
    }

    fn low_latency(&self, peer: &PeerParams) -> Option<&'static str> {
        peer.lhdcv5_low_latency.then_some("LHDC V5 low latency")
    }

    /// A set bit rate; the plan steps both sides of the frames-per-packet
    /// boundaries and Android's top ABR rate
    fn rate_steps(&self, c: &EncoderConfig) -> Option<RateSteps> {
        Some(RateSteps::Kbps { range: set_kbps_range(c), marks: &[400] })
    }

    fn frames_per_packet_at(&self, c: &EncoderConfig, kbps: u32) -> Option<u32> {
        Some(set_kbps_frames_per_packet(c, kbps) as u32)
    }
}
