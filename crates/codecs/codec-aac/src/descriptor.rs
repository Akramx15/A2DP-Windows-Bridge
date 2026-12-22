//! AAC's descriptor: its negotiation and its encoder, for crate codec's
//! registry

#[cfg(feature = "encoder")]
use a2dp_caps::dev::AAC_KBPS;
use codec_api::{Asks, CodecKind, Negotiate, Quality, RemoteCaps, StreamAsk};
#[cfg(feature = "encoder")]
use codec_api::{BudgetLevel, Codec, Encoder, EncoderConfig, EncoderError, PeerParams, RateSteps};

#[cfg(feature = "encoder")]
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

    /// Variable bit rate: asked for by name with ABR on, where the sink
    /// lists it
    fn asks(&self, ask: &StreamAsk, remote: &RemoteCaps) -> Asks {
        Asks { vbr: ask.wanted.vbr && ask.named && remote.aac_vbr(), ..Asks::default() }
    }
}

#[cfg(feature = "encoder")]
impl Codec for AacCodec {
    fn create(&self, config: &EncoderConfig) -> Result<Box<dyn Encoder>, EncoderError> {
        Ok(Box::new(AacEncoder::new(config)?))
    }

    /// The largest bit rate of the configuration
    fn peer(
        &self,
        remote: &RemoteCaps,
        _ask: &StreamAsk,
        _channels: u32,
        _asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        peer.aac_max_bitrate = remote.aac_max_bitrate();
        Vec::new()
    }

    /// ABR is the variable bit rate the configuration has
    fn stream_abr(&self, ask: &StreamAsk, asks: Asks) -> bool {
        ask.abr && asks.vbr
    }

    fn sink_max_listed(&self, peer: &PeerParams) -> bool {
        peer.aac_max_bitrate != 0
    }

    /// 192 kbps at most, 128 kbps when low (or the sink's maximum if lower)
    fn apply_budget(&self, level: BudgetLevel, config: &mut EncoderConfig) {
        let budget = match level {
            BudgetLevel::Modest => 192_000,
            BudgetLevel::Low => 128_000,
        };
        let sink = config.peer.aac_max_bitrate;
        config.peer.aac_max_bitrate = if sink == 0 { budget } else { sink.min(budget) };
    }

    /// A set bit rate: the encoder caps it at what one packet carries and
    /// at the configuration's maximum
    fn rate_steps(&self, c: &EncoderConfig) -> Option<RateSteps> {
        let payload = (u64::from(c.mtu) * 8 * u64::from(c.sample_rate) / 1024 / 1000) as u32;
        let mut hi = (*AAC_KBPS.end()).min(payload);
        if c.peer.aac_max_bitrate > 0 {
            hi = hi.min(c.peer.aac_max_bitrate / 1000);
        }
        let lo = *AAC_KBPS.start();
        Some(RateSteps::Kbps { range: lo..=hi.max(lo), marks: &[128, 192, 256, 320] })
    }
}
