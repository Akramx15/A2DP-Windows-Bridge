//! The negotiation half of a codec's descriptor: [`Negotiate`].
//!
//! Each codec family implements it in its own crate (codec-sbc, codec-ldac,
//! ...), beside its encoder, and crate codec hands the descriptors out by
//! kind (`codec::descriptor`). A codec that is not built in has none. The
//! methods run when a stream is set up, never per packet.
//!
//! For now the families' implementations delegate to [`RemoteCaps`]; the
//! parsing and the configuration bytes move into the families later.

use crate::caps::{Asks, ConfigError, Configuration, RemoteCaps};
use crate::sbc::SbcParams;
use crate::{CodecKind, Quality};

/// What a sink lists for one codec, as the codec settings offer it
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    /// Sample rates, lowest first (empty: not said)
    pub rates: Vec<u32>,
    /// Bit depths (empty: not said, or no choice)
    pub depths: Vec<u32>,
    /// The largest bit rate in bps (0 = not said)
    pub max_bitrate: u32,
}

/// How one codec negotiates a stream with a sink
pub trait Negotiate: Sync {
    fn kind(&self) -> CodecKind;

    /// Highest capture sample rate the codec takes
    fn max_sample_rate(&self) -> u32 {
        self.kind().max_sample_rate()
    }

    /// Only in developer mode ([`CodecKind::developer_only`])
    fn developer_only(&self) -> bool {
        self.kind().developer_only()
    }

    /// The codec whose remote SEP and local endpoint this one streams on
    fn shares_endpoint_of(&self) -> CodecKind {
        self.kind().shares_endpoint_of()
    }

    /// The capture rate a stream to `remote` runs at for the `preferred`
    /// one (the profile's, the source's or Auto's), in `quality`
    fn pick_rate(&self, remote: &RemoteCaps, preferred: u32, quality: Quality) -> u32;

    /// The bit depth of a stream at `sample_rate`. `want_16`: the profile
    /// asks for 16-bit, or a 16-bit source is matched (developer mode).
    fn bits(&self, _remote: &RemoteCaps, _sample_rate: u32, _want_16: bool) -> u8 {
        16
    }

    /// The encoder has an adaptive bit rate that follows the send queue
    fn abr_capable(&self) -> bool {
        false
    }

    /// What `remote` lists for the codec
    fn listed(&self, remote: &RemoteCaps) -> Listed {
        let kind = self.kind();
        Listed {
            rates: remote.listed_sample_rates(kind),
            depths: remote.listed_bit_depths(kind),
            max_bitrate: remote.listed_max_bitrate(kind),
        }
    }

    /// The SET_CONFIGURATION of a stream to `remote`
    /// ([`RemoteCaps::configuration_with`])
    fn configure(
        &self,
        remote: &RemoteCaps,
        sample_rate: u32,
        channels: u32,
        bits: u8,
        asks: Asks,
        sbc: SbcParams,
    ) -> Result<Configuration, ConfigError> {
        remote.configuration_with(self.kind(), sample_rate, channels, bits, asks, sbc)
    }
}
