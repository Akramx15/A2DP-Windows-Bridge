//! Plays a test tone as SBC to the virtual headphones of tools/emu over the
//! whole stack, and writes the HCI capture bluecaster_decode checks:
//!
//! `cargo run -p bt-stack --example sbc_smoke -- 127.0.0.1:PORT
//! 00:A2:D0:00:00:02 OUT.pklg [SECONDS] [ROUNDS]`
//!
//! Start tools/emu/emu_sink.py on the port first. Exits with an error when
//! any step fails or any packet was dropped.

use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use a2dp_caps::sbc::{Allocation, ChannelMode, SbcConfig};
use bt_hci::capture::{HciCapture, Keep};
use bt_stack::{BdAddr, Config, Event, KeyStore, LocalEndpoint, RemoteEndpoint, Stack, StreamConfig};
use codec_sbc::SbcFrameEncoder;
use hci_transport::{Transport, TransportConfig};
use media_queue::{LinkStats, MediaPacket, MediaSink};
use test_signal::{Signal, SignalGen};

const RATE: u32 = 44_100;
/// 44.1 kHz, joint stereo, 16 blocks, 8 subbands, loudness, bitpool 2 to 53
const SBC: [u8; 4] = [0x21, 0x15, 2, 53];
/// Everything a source may offer
const SBC_ALL: [u8; 4] = [0xFF, 0xFF, 2, 53];
/// SBC frames in a packet: the count has four bits
const MAX_FRAMES: usize = 15;

/// Keys for this run only
#[derive(Default)]
struct Keys(Vec<(BdAddr, [u8; 16])>);

impl KeyStore for Keys {
    fn link_key(&mut self, addr: BdAddr) -> Option<[u8; 16]> {
        self.0.iter().find(|k| k.0 == addr).map(|k| k.1)
    }

    fn store(&mut self, addr: BdAddr, key: [u8; 16], _key_type: u8) {
        self.0.retain(|k| k.0 != addr);
        self.0.push((addr, key));
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt().init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [port, sink, capture_path, rest @ ..] = &args[..] else {
        return Err("usage: sbc_smoke HOST:PORT ADDRESS OUT.pklg [SECONDS] [ROUNDS]".into());
    };
    let addr: BdAddr = sink.parse().map_err(|_| "not a Bluetooth address")?;
    let seconds: f64 = rest.first().map_or(Ok(5.0), |s| s.parse())?;
    let rounds: u32 = rest.get(1).map_or(Ok(1), |s| s.parse())?;

    let capture = HciCapture::new();
    capture.set_keep(Keep { audio: true, private: false });
    capture.start(Path::new(capture_path))?;
    let stats = Arc::new(LinkStats::default());
    let config = Config {
        local_name: "BlueCaster smoke test".into(),
        class_of_device: 0x20_0428,
        page_timeout: Duration::from_millis(20_480),
        pair_incoming: false,
        media_flush: Some(Duration::from_millis(100)),
        endpoints: vec![LocalEndpoint { codec_type: 0, info: SBC_ALL.to_vec() }],
    };
    let transport = Transport { config: TransportConfig::Tcp(port.clone()), on_shared_radio: None };
    let (stack, events) =
        Stack::start(config, Box::new(transport), capture.clone(), Box::<Keys>::default(), stats.clone())?;
    let mut media = stack.take_media_sink().ok_or("no media sink")?;

    for _ in 0..rounds {
        let endpoints = connect(&stack, addr)?;
        println!("{} endpoints", endpoints.len());
        let sbc = endpoints.iter().find(|e| e.codec_type == 0).ok_or("no SBC endpoint")?;
        let config = StreamConfig {
            local_seid: 1,
            remote_seid: sbc.seid,
            codec_type: 0,
            info: SBC.to_vec(),
            delay_reporting: sbc.delay_reporting,
        };
        let payload = stack.configure(addr, config)?;
        stack.start_stream(addr)?;
        let (packets, frames) = play(&mut media, payload, seconds)?;
        stack.suspend(addr)?;
        stack.close(addr)?;
        stack.disconnect(addr)?;
        println!("sent {packets} packets, {frames} frames");
    }
    drop(stack);
    capture.stop();
    for e in events.try_iter().filter(|e| !matches!(e, Event::Ready(_) | Event::Connected { .. })) {
        println!("event {e:?}");
    }
    let drops = stats.queue_drops.load(Ordering::Relaxed);
    if drops > 0 { Err(format!("{drops} packets dropped").into()) } else { Ok(()) }
}

/// Three tries: the stack leaves further ones to its caller
fn connect(stack: &Stack, addr: BdAddr) -> Result<Vec<RemoteEndpoint>, bt_stack::Error> {
    for _ in 0..2 {
        match stack.connect(addr) {
            Err(e @ bt_stack::Error::Connect(_)) => println!("{e}, once more"),
            result => return result,
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    stack.connect(addr)
}

/// Encodes and queues the tone in real time
fn play(media: &mut MediaSink, payload: usize, seconds: f64) -> Result<(u32, u32), Box<dyn Error>> {
    let mut encoder = SbcFrameEncoder::new(SbcConfig {
        sample_rate: RATE,
        channel_mode: ChannelMode::JointStereo,
        blocks: 16,
        subbands: 8,
        allocation: Allocation::Loudness,
        bitpool: 53,
    })?;
    let samples = encoder.pcm_samples();
    let per_packet = ((payload.min(1005) - 1) / encoder.max_frame_len()).min(MAX_FRAMES);
    let mut tone = SignalGen::new(Signal::default(), RATE);
    let mut pcm = vec![0i16; samples];
    let (start, mut packets, mut frames) = (Instant::now(), 0u32, 0u32);
    let frame_samples = (samples / 2) as u32;
    while f64::from(frames * frame_samples) < seconds * f64::from(RATE) {
        let mut packet = MediaPacket { timestamp: frames * frame_samples, ..MediaPacket::default() };
        packet.data[0] = per_packet as u8;
        let mut len = 1;
        for _ in 0..per_packet {
            for sample in pcm.as_chunks_mut::<2>().0 {
                let [l, r] = tone.next_frame();
                sample[0] = (l * 32767.0) as i16;
                sample[1] = (r * 32767.0) as i16;
            }
            len += encoder.encode(&pcm, &mut packet.data[len..])?;
            frames += 1;
        }
        packet.len = len as u16;
        // When its audio would have been captured
        let due = Duration::from_secs_f64(f64::from(frames * frame_samples) / f64::from(RATE));
        std::thread::sleep(due.saturating_sub(start.elapsed()));
        if !media.send(&packet) {
            return Err("the stream stopped".into());
        }
        packets += 1;
    }
    Ok((packets, frames))
}
