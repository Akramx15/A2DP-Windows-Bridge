//! LHDC V5's descriptor: its negotiation and its encoder, for crate codec's
//! registry

use codec_api::{Asks, CodecKind, Negotiate, Quality, RemoteCaps, StreamAsk};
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

    /// Low latency (P9[6]), the card's setting (issue #543)
    fn asks(&self, ask: &StreamAsk, _remote: &RemoteCaps) -> Asks {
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
        remote: &RemoteCaps,
        _ask: &StreamAsk,
        _channels: u32,
        asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        peer.lhdcv5_low_latency = remote.lhdcv5_low_latency(asks);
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
