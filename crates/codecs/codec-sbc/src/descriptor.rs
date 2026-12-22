//! The descriptors of SBC, SBC XQ and FastStream: their negotiation and
//! their encoders, for crate codec's registry

use a2dp_caps::caps::{ConfigError, ConfigRequest, LocalEndpoint};
use codec_api::{
    Accept, Asks, BudgetLevel, Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Listed, Negotiate, Offer,
    PeerParams, Quality, RateSteps, Refusal, Remote, Retry, Setup, StreamAsk,
};

use crate::a2dp;
use crate::{FastStreamEncoder, SbcEncoder, max_bitpool};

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

    fn local_endpoint(&self) -> Option<LocalEndpoint> {
        match self.0 {
            CodecKind::FastStream => Some(a2dp::faststream_endpoint()),
            CodecKind::Sbc => Some(a2dp::sbc_endpoint()),
            _ => None,
        }
    }

    fn sink_endpoint(&self) -> Option<LocalEndpoint> {
        match self.0 {
            CodecKind::FastStream => Some(a2dp::faststream_sink_endpoint()),
            CodecKind::Sbc => Some(a2dp::sbc_sink_endpoint()),
            _ => None,
        }
    }

    fn accept(&self, offer: &Offer) -> Accept {
        match self.0 {
            CodecKind::FastStream => a2dp::faststream_accept(offer),
            _ => {
                a2dp::sbc_log_taken(offer);
                Accept::Taken
            }
        }
    }

    /// SBC (SBC XQ reads its offer): the first SEP that allows SBC XQ, else
    /// the last. FastStream: the first.
    fn prefer(&self, held: &Offer, new: &Offer) -> bool {
        self.is_sbc() && a2dp::sbc_prefer(held, new)
    }

    fn usable(&self, offer: &Offer) -> bool {
        a2dp::sbc_usable(self.0, offer)
    }

    fn widen(&self, offer: &mut Offer) {
        match self.0 {
            CodecKind::FastStream => a2dp::faststream_widen(offer),
            _ => a2dp::sbc_widen(offer),
        }
    }

    fn forced(&self, listed: Option<&Offer>) -> Option<Vec<u8>> {
        match self.0 {
            CodecKind::FastStream => self.local_endpoint().map(|ep| ep.caps),
            kind => Some(a2dp::sbc_forced(kind, listed)),
        }
    }

    fn listed(&self, offer: &Offer) -> Listed {
        match self.0 {
            CodecKind::FastStream => a2dp::faststream_listed(offer),
            _ => a2dp::sbc_listed(offer),
        }
    }

    /// SBC and SBC XQ: 44.1 kHz when preferred, else 48 kHz. FastStream:
    /// 44.1 or 48 kHz as the sink lists them.
    fn pick_rate(&self, remote: &dyn Remote, preferred: u32, _quality: Quality) -> u32 {
        match self.0 {
            CodecKind::FastStream => a2dp::faststream_pick_rate(remote.offer(self.0), preferred),
            _ if preferred != 44100 => 48000,
            _ => preferred,
        }
    }

    fn configure(&self, offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
        match self.0 {
            CodecKind::FastStream => a2dp::faststream_configure(offer, setup),
            kind => a2dp::sbc_configure(kind, offer, setup),
        }
    }

    /// SBC XQ refused (by a device that lists dual channel but does not
    /// take it): plain SBC, with the same rates, channels and bits
    fn on_refusal(&self, _refusal: Refusal, _asks: Asks) -> Retry {
        match self.0 {
            CodecKind::SbcXq => Retry::FallBackTo(CodecKind::Sbc),
            _ => Retry::No,
        }
    }
}

impl SbcFamily {
    fn is_sbc(&self) -> bool {
        self.0 != CodecKind::FastStream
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

    /// SBC and SBC XQ: the frame setup of the SET_CONFIGURATION (what the
    /// sink does not list falls back to the default, said in the notes) and
    /// the bitpool the profile asks for
    fn peer(
        &self,
        remote: &dyn Remote,
        ask: &StreamAsk,
        _channels: u32,
        _asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        if !self.is_sbc() {
            return Vec::new();
        }
        let (sbc, notes) = a2dp::params(self.0, remote.offer(self.0), ask.sbc);
        peer.sbc = sbc;
        peer.sbc_bitpool = if self.0 == CodecKind::SbcXq { ask.sbcxq_bitpool } else { ask.sbc_bitpool };
        notes
    }

    /// SBC and SBC XQ's adaptive bitpool: only when the profile asks for
    /// that codec itself with ABR on. A profile's ABR was LDAC's and LHDC
    /// V5's: Auto, or a fallback from LDAC, landing on SBC keeps the fixed
    /// bitpool. FastStream has none.
    fn stream_abr(&self, ask: &StreamAsk, _asks: Asks) -> bool {
        self.is_sbc() && ask.abr && ask.named
    }

    fn sink_max_listed(&self, peer: &PeerParams) -> bool {
        self.is_sbc() && peer.sbc_max_bitpool >= 2
    }

    /// SBC: bitpool 35 (229 / 249 kbps), 29 when low (196 / 213 kbps),
    /// joint stereo; the sink's range still applies
    fn apply_budget(&self, level: BudgetLevel, config: &mut EncoderConfig) {
        if self.0 == CodecKind::Sbc {
            config.peer.sbc_bitpool = match level {
                BudgetLevel::Modest => 35,
                BudgetLevel::Low => 29,
            };
        }
    }

    /// SBC and SBC XQ: the bitpool, from the sink's smallest up to the
    /// codec's largest within the sink's
    fn rate_steps(&self, c: &EncoderConfig) -> Option<RateSteps> {
        if !self.is_sbc() {
            return None;
        }
        let cap = max_bitpool(self.0, c.sample_rate, c.peer.sbc_unlisted);
        let hi = match c.peer.sbc_max_bitpool {
            0 => cap,
            m => m.min(cap),
        };
        let lo = c.peer.sbc_min_bitpool.max(2).min(hi);
        Some(RateSteps::Bitpool(lo..=hi))
    }
}
