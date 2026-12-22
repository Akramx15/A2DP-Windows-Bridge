//! How SBC, SBC XQ and FastStream read a device's codec information and
//! build their configuration (the negotiation half of their descriptors,
//! [`crate::SbcFamily`])

use a2dp_caps::caps::{
    CODEC_TYPE_VENDOR, ConfigError, ConfigRequest, FASTSTREAM_CODEC_ID, FASTSTREAM_VENDOR_ID, LocalEndpoint,
    vendor_header,
};
use codec_api::{Accept, CodecKind, Listed, Offer, Setup};

/// The log target of the negotiation's lines, as before they moved here
const LOG_TARGET: &str = "a2dp_caps::caps";

// FastStream (PipeWire a2dp-codec-caps.h, a2dp_faststream_t): 8 bytes, byte
// 6 direction (0x01 sink = music to the headset, 0x02 source = voice back),
// byte 7 low nibble the sink rates (0x02 44.1k, 0x01 48k), high nibble the
// source rate (0x2 16k). BlueCaster offers and configures the sink direction
// only.
const FASTSTREAM_INFO_LEN: usize = 8;
const FASTSTREAM_DIRECTION_SINK: u8 = 0x01;
const FASTSTREAM_SINK_44100: u8 = 0x02;
const FASTSTREAM_SINK_48000: u8 = 0x01;
const FASTSTREAM_SINK_MASK: u8 = 0x03;

/// FastStream codec information: the vendor header, then `tail` (8 bytes
/// in all)
fn faststream_element(tail: &[u8]) -> Vec<u8> {
    let mut info = vendor_header(FASTSTREAM_VENDOR_ID, FASTSTREAM_CODEC_ID);
    info.extend_from_slice(tail);
    info.resize(FASTSTREAM_INFO_LEN, 0);
    info
}

/// FastStream: music to the sink at 44.1 / 48 kHz, no voice backchannel
pub(crate) fn faststream_endpoint() -> LocalEndpoint {
    LocalEndpoint {
        kind: CodecKind::FastStream,
        codec_type: CODEC_TYPE_VENDOR,
        caps: faststream_element(&[FASTSTREAM_DIRECTION_SINK, FASTSTREAM_SINK_44100 | FASTSTREAM_SINK_48000]),
        config: faststream_element(&[FASTSTREAM_DIRECTION_SINK, FASTSTREAM_SINK_48000]),
    }
}

/// The A2DP sink tool's FastStream endpoint: the same capabilities
pub(crate) fn faststream_sink_endpoint() -> LocalEndpoint {
    LocalEndpoint { config: Vec::new(), ..faststream_endpoint() }
}

/// FastStream sink (music) rates: 0x02 44.1k, 0x01 48k
fn faststream_rates(offer: &Offer) -> u8 {
    offer.byte(7) & FASTSTREAM_SINK_MASK
}

/// The music direction at 44.1 or 48 kHz
pub(crate) fn faststream_accept(info: &[u8]) -> Accept {
    let byte = |i: usize| info.get(i).copied().unwrap_or(0);
    let rates = byte(7) & FASTSTREAM_SINK_MASK;
    if info.len() < FASTSTREAM_INFO_LEN || byte(6) & FASTSTREAM_DIRECTION_SINK == 0 || rates == 0 {
        return Accept::Ignored("no music direction at 44.1 / 48 kHz");
    }
    Accept::Taken
}

pub(crate) fn faststream_listed(offer: &Offer) -> Listed {
    let rates = faststream_rates(offer);
    let rates = [(FASTSTREAM_SINK_44100, 44100), (FASTSTREAM_SINK_48000, 48000)]
        .into_iter()
        .filter(|&(bit, _)| rates & bit != 0)
        .map(|(_, rate)| rate)
        .collect();
    Listed { rates, ..Listed::default() }
}

/// Every rate of the music direction
pub(crate) fn faststream_widen(offer: &mut Offer) {
    if let Some(rates) = offer.info.get_mut(7) {
        *rates |= FASTSTREAM_SINK_44100 | FASTSTREAM_SINK_48000;
    }
}

/// Capture rate for FastStream: 44.1 or 48 kHz as the sink lists them,
/// preferring `wanted` (other rates: 48k, then 44.1k)
pub(crate) fn faststream_pick_rate(offer: &Offer, wanted: u32) -> u32 {
    let rates = faststream_rates(offer);
    let has441 = rates & FASTSTREAM_SINK_44100 != 0;
    let has48 = rates & FASTSTREAM_SINK_48000 != 0;
    let rate = if (wanted == 44100 && has441) || !has48 { 44100 } else { 48000 };
    tracing::debug!(target: LOG_TARGET, "caps: FastStream rate {wanted} -> {rate} (rates 0x{rates:02x})");
    rate
}

/// The music direction at one rate; stereo on the wire (the encoder
/// duplicates mono input)
pub(crate) fn faststream_configure(offer: &Offer, setup: &Setup) -> Result<ConfigRequest, ConfigError> {
    let freq = match setup.sample_rate {
        44100 => FASTSTREAM_SINK_44100,
        48000 => FASTSTREAM_SINK_48000,
        _ => 0,
    };
    if freq & faststream_rates(offer) == 0 {
        return Err(ConfigError::SampleRate(CodecKind::FastStream, setup.sample_rate));
    }
    let mut info = vendor_header(FASTSTREAM_VENDOR_ID, FASTSTREAM_CODEC_ID);
    info.extend_from_slice(&[FASTSTREAM_DIRECTION_SINK, freq]);
    Ok(ConfigRequest::Vendor(info))
}
