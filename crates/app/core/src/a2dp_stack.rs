//! The codecs' side of the stack's A2DP boundary: the stack (bt-host)
//! knows no codec and hands a device's stream endpoints up as raw codec
//! information ([`RemoteSeps`]). This reads them into [`RemoteCaps`] and
//! tells the stack what to log and ask for while the discovery runs
//! ([`Observer`]).
//!
//! The info lines written here keep their text: the diagnostics and the
//! emulator test read them ("remote supports …", "capability discovery
//! complete (…)"). The stack logs them where it was before, under its own
//! target.

use std::sync::{Arc, Mutex};

use bt_host::a2dp::{A2dpSetup, CapsObserver, RawSep, RemoteSeps, SepHint};
use codec::CodecKind;
use codec::caps::{AacCapabilities, CODEC_TYPE_AAC, CODEC_TYPE_SBC, RemoteCaps, SbcCapabilities, VendorCapability};

/// What the stack takes from the codecs when it starts
pub fn setup() -> A2dpSetup {
    A2dpSetup { observer: Arc::new(Observer), ..A2dpSetup::default() }
}

/// The last endpoints read and what was read from them: the discovery's
/// summary and the connect that follows it read the same ones
static LAST: Mutex<Option<(RemoteSeps, RemoteCaps)>> = Mutex::new(None);

/// What a device's endpoints offer, read in the order they arrived
pub fn remote_caps(seps: &RemoteSeps) -> RemoteCaps {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, caps)) = last.as_ref()
        && s == seps
    {
        return caps.clone();
    }
    let caps = read(seps);
    *last = Some((seps.clone(), caps.clone()));
    caps
}

fn read(seps: &RemoteSeps) -> RemoteCaps {
    let mut caps = RemoteCaps::default();
    for sep in &seps.seps {
        caps.add_raw(sep.seid, sep.codec_type, &sep.info);
    }
    caps.audio_sinks = seps.audio_sinks;
    caps.audio_sinks_in_use = seps.audio_sinks_in_use;
    caps
}

/// Tells the stack what a device's endpoints are while it discovers them
pub struct Observer;

impl CapsObserver for Observer {
    fn sep(&self, sep: &RawSep) -> SepHint {
        let seid = sep.seid;
        let info = sep.info.as_slice();
        match sep.codec_type {
            CODEC_TYPE_SBC => {
                let log = SbcCapabilities::from_info(info).map(|sbc| {
                    format!(
                        "remote supports SBC (SEID {seid}, frequencies 0x{:X}, channel modes 0x{:X}, blocks 0x{:X}, \
                         subbands 0x{:X}, allocation 0x{:X}, bitpool {}-{}){}",
                        sbc.sampling_frequency,
                        sbc.channel_mode,
                        sbc.block_length,
                        sbc.subbands,
                        sbc.allocation_method,
                        sbc.min_bitpool,
                        sbc.max_bitpool,
                        match sbc.xq_refusal() {
                            None => " - SBC XQ possible".to_string(),
                            Some(why) => format!(" - no SBC XQ: {why}"),
                        }
                    )
                });
                SepHint { wants_link_clock: false, log }
            }
            CODEC_TYPE_AAC => {
                let log = AacCapabilities::from_info(info).map(|aac| {
                    format!(
                        "remote supports AAC (SEID {seid}, object types 0x{:X}, frequencies 0x{:X}, channels 0x{:X}, \
                         bit rate {}, VBR {}){}",
                        aac.object_types,
                        aac.sampling_frequency,
                        aac.channels,
                        aac.bit_rate,
                        aac.vbr,
                        if aac.usable() { "" } else { " - not usable" }
                    )
                });
                SepHint { wants_link_clock: false, log }
            }
            // Whether a vendor codec is taken does not depend on the
            // endpoints before it
            _ => match RemoteCaps::default().add_vendor(seid, info) {
                VendorCapability::Taken(kind) => SepHint {
                    wants_link_clock: codec::descriptor(kind).is_some_and(|c| c.wants_link_clock()),
                    log: Some(format!("remote supports {kind} (SEID {seid}, {info:02X?})")),
                },
                VendorCapability::Ignored(kind, why) => SepHint {
                    wants_link_clock: false,
                    log: Some(format!("remote supports {kind} (SEID {seid}) - {why}, ignored")),
                },
                VendorCapability::AptxAdaptive => SepHint {
                    wants_link_clock: false,
                    log: Some(format!(
                        "remote supports aptX Adaptive (SEID {seid}) - not built in; classic aptX is used only \
                         if the remote lists it"
                    )),
                },
                VendorCapability::Unknown { vendor_id, codec_id } => SepHint {
                    wants_link_clock: false,
                    log: Some(format!(
                        "remote vendor codec 0x{vendor_id:08X}/0x{codec_id:04X} (SEID {seid}) - unsupported"
                    )),
                },
                VendorCapability::TooShort => SepHint::default(),
            },
        }
    }

    fn summary(&self, seps: &RemoteSeps) -> String {
        let c = remote_caps(seps);
        format!(
            "LDAC={} aptX HD={} aptX LL={} aptX={} aptX Adaptive={}{} SBC={} SBC XQ={} AAC={} LHDC V5={} Opus={} \
             Opus 05={} SSC={} FastStream={}{}",
            c.ldac.is_some(),
            c.aptx_hd.is_some(),
            c.aptx_ll.is_some(),
            c.aptx.is_some(),
            c.aptx_adaptive,
            if c.aptx_adaptive && c.aptxad.is_none() { " [not usable]" } else { "" },
            c.sbc.is_some(),
            c.has(CodecKind::SbcXq),
            c.aac.is_some(),
            c.lhdcv5.is_some(),
            c.opus.is_some(),
            c.opus05.is_some(),
            c.ssc.is_some(),
            c.faststream.is_some(),
            if c.audio_sinks_in_use > 0 {
                format!(", {} of {} audio sink SEP(s) in use", c.audio_sinks_in_use, c.audio_sinks)
            } else {
                String::new()
            }
        )
    }

    fn output_summary(&self, seps: &RemoteSeps) -> String {
        format!("best: {:?}", remote_caps(seps).best())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sep(seid: u8, codec_type: u8, info: &[u8]) -> RawSep {
        RawSep { seid, codec_type, info: info.to_vec() }
    }

    const LDAC: [u8; 8] = [0x2D, 0x01, 0x00, 0x00, 0xAA, 0x00, 0x3C, 0x07];

    fn emulator_sink() -> RemoteSeps {
        RemoteSeps {
            seps: vec![
                sep(1, CODEC_TYPE_SBC, &[0xFF, 0xFF, 2, 53]),
                sep(2, CODEC_TYPE_AAC, &[0xC0, 0x01, 0x8C, 0x84, 0xE2, 0x00]),
                sep(6, 0xFF, &LDAC),
                // Mono-only aptX: ignored
                sep(7, 0xFF, &[0x4F, 0x00, 0x00, 0x00, 0x01, 0x00, 0x21]),
                sep(8, 0xFF, &[0x34, 0x12, 0x00, 0x00, 0x78, 0x56, 0x00]),
            ],
            audio_sinks: 6,
            audio_sinks_in_use: 1,
        }
    }

    #[test]
    fn endpoints_read_as_the_stack_read_them_before() {
        let seps = emulator_sink();
        let mut before = RemoteCaps::default();
        before.add_sbc_caps(
            1,
            SbcCapabilities {
                sampling_frequency: 0x0F,
                channel_mode: 0x0F,
                block_length: 0x0F,
                subbands: 0x03,
                allocation_method: 0x03,
                min_bitpool: 2,
                max_bitpool: 53,
            },
        );
        before.add_aac_caps(
            2,
            AacCapabilities {
                object_types: 0x60,
                sampling_frequency: 0x018,
                channels: 0x0C,
                bit_rate: 320_000,
                vbr: true,
            },
        );
        before.add_vendor(6, &LDAC);
        before.add_vendor(7, &seps.seps[3].info);
        before.add_vendor(8, &seps.seps[4].info);
        before.audio_sinks = 6;
        before.audio_sinks_in_use = 1;
        assert_eq!(read(&seps), before);
        assert_eq!(remote_caps(&seps), before);
        // The second read is the first's
        assert_eq!(remote_caps(&seps), before);
    }

    #[test]
    fn the_log_lines_keep_their_text() {
        let seps = emulator_sink();
        let lines: Vec<_> = seps.seps.iter().map(|s| Observer.sep(s)).collect();
        assert_eq!(
            lines[0].log.as_deref(),
            Some(
                "remote supports SBC (SEID 1, frequencies 0xF, channel modes 0xF, blocks 0xF, subbands 0x3, \
                 allocation 0x3, bitpool 2-53) - SBC XQ possible"
            )
        );
        assert_eq!(
            lines[1].log.as_deref(),
            Some(
                "remote supports AAC (SEID 2, object types 0x60, frequencies 0x18, channels 0xC, bit rate 320000, \
                 VBR true)"
            )
        );
        assert_eq!(lines[2].log.as_deref(), Some("remote supports LDAC (SEID 6, [2D, 01, 00, 00, AA, 00, 3C, 07])"));
        assert_eq!(lines[3].log.as_deref(), Some("remote supports aptX (SEID 7) - no stereo, ignored"));
        assert_eq!(lines[4].log.as_deref(), Some("remote vendor codec 0x00001234/0x5678 (SEID 8) - unsupported"));
        assert!(lines.iter().all(|h| !h.wants_link_clock));
        assert_eq!(
            Observer.summary(&seps),
            "LDAC=true aptX HD=false aptX LL=false aptX=false aptX Adaptive=false SBC=true SBC XQ=true AAC=true \
             LHDC V5=false Opus=false Opus 05=false SSC=false FastStream=false, 1 of 6 audio sink SEP(s) in use"
        );
        assert_eq!(Observer.output_summary(&seps), "best: Some(Ldac)");
        // No SBC XQ, an AAC that is not usable, too short to read
        let odd = Observer.sep(&sep(1, CODEC_TYPE_SBC, &[0x21, 0x15, 2, 35])).log.unwrap();
        assert!(odd.ends_with("bitpool 2-35) - no SBC XQ: no dual channel"), "{odd}");
        let he = Observer.sep(&sep(2, CODEC_TYPE_AAC, &[0x04, 0x01, 0x88, 0x00, 0x00, 0x00])).log.unwrap();
        assert!(he.ends_with("bit rate 0, VBR false) - not usable"), "{he}");
        assert_eq!(Observer.sep(&sep(1, CODEC_TYPE_SBC, &[0xFF])), SepHint::default());
        assert_eq!(Observer.sep(&sep(9, 0xFF, &[0x4F, 0x00])), SepHint::default());
    }

    #[test]
    fn aptx_adaptive_asks_for_the_piconet_clock_when_built_in() {
        let mut info = vec![0xD7, 0x00, 0x00, 0x00, 0xAD, 0x00];
        info.extend_from_slice(&[0x10, 0x02]);
        info.resize(30, 0);
        let hint = Observer.sep(&sep(4, 0xFF, &info));
        assert_eq!(hint.wants_link_clock, codec::descriptor(CodecKind::AptxAdaptive).is_some());
        assert!(hint.log.unwrap().starts_with("remote supports aptX Adaptive (SEID 4"));
    }
}
