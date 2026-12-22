//! SSC's descriptor: its negotiation and its encoder, for crate codec's
//! registry

#[cfg(feature = "encoder")]
use codec_api::{Asks, Codec, Encoder, EncoderConfig, EncoderError, PeerParams, StreamAsk};
use codec_api::{CodecKind, Negotiate, Quality, RemoteCaps};

#[cfg(feature = "encoder")]
use crate::SscEncoder;

#[derive(Debug)]
pub struct SscCodec;

pub static SSC: SscCodec = SscCodec;

impl Negotiate for SscCodec {
    fn kind(&self) -> CodecKind {
        CodecKind::Ssc
    }

    /// The rate when the sink lists a mode at it, else 48, 44.1 or 96 kHz
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, _quality: Quality) -> u32 {
        remote.pick_ssc_sample_rate(preferred)
    }

    /// By the mode: 24-bit at 96 kHz, 16-bit at 44.1 kHz, at 48 kHz 24-bit
    /// (HiFi) where listed unless 16-bit is wanted and listed too
    fn bits(&self, remote: &RemoteCaps, sample_rate: u32, want_16: bool) -> u8 {
        remote.ssc_bits(sample_rate, want_16)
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
        remote: &RemoteCaps,
        _ask: &StreamAsk,
        _channels: u32,
        _asks: Asks,
        peer: &mut PeerParams,
    ) -> Vec<String> {
        peer.ssc_unlimited = remote.ssc_unlimited();
        Vec::new()
    }
}
