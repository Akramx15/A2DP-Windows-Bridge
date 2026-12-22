//! The descriptors of SBC, SBC XQ and FastStream: their negotiation and
//! their encoders, for crate codec's registry

use codec_api::{
    Asks, BudgetLevel, Codec, CodecKind, Encoder, EncoderConfig, EncoderError, Negotiate, PeerParams, Quality,
    RateSteps, Refusal, RemoteCaps, Retry, StreamAsk,
};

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

    /// SBC and SBC XQ: 44.1 kHz when preferred, else 48 kHz. FastStream:
    /// 44.1 or 48 kHz as the sink lists them.
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        match self.0 {
            CodecKind::FastStream => remote.pick_faststream_sample_rate(preferred),
            _ if preferred != 44100 => 48000,
            _ => preferred,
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
        remote: &RemoteCaps,
        ask: &StreamAsk,
        _channels: u32,
        _asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        if !self.is_sbc() {
            return Vec::new();
        }
        let (sbc, notes) = remote.sbc_params(self.0, ask.sbc);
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
