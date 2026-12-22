//! The A2DP path allocates nothing per frame or packet once a stream runs:
//! the encoder and the packetizer with the codec's packet rules, the
//! encode thread's work for each encoder output. Counted by a global
//! allocator, per thread, so the test harness's own threads do not count.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use codec::{CodecKind, EncoderConfig, Pcm, PcmFormat, PeerParams, Quality};
use pipeline::packetizer::Packetizer;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn count() {
    if COUNTING.with(Cell::get) {
        ALLOCATIONS.with(|a| a.set(a.get() + 1));
    }
}

// SAFETY: forwards to the system allocator; the counting touches only
// const-initialized thread locals (no allocation, no reentrancy)
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: same contract as the caller's
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: same contract as the caller's
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        // SAFETY: same contract as the caller's
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as the caller's
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn allocations_in(f: impl FnOnce()) -> u64 {
    ALLOCATIONS.with(|a| a.set(0));
    COUNTING.with(|c| c.set(true));
    f();
    COUNTING.with(|c| c.set(false));
    ALLOCATIONS.with(Cell::get)
}

/// `kind` at 48 kHz stereo: encodes and packs `encodes` blocks of a tone
/// after a few to start with; the allocations in those and the packets
/// sent. None when this build has no `kind`.
fn encode_and_pack(kind: CodecKind, bits: u8, encodes: usize) -> Option<(u64, u32)> {
    encode_and_pack_with(kind, bits, encodes, false, PeerParams::default())
}

/// [`encode_and_pack`] with ABR as `abr` (the queue depth the encode thread
/// hands over goes up and down) and the codec family's part of the setup
fn encode_and_pack_with(kind: CodecKind, bits: u8, encodes: usize, abr: bool, peer: PeerParams) -> Option<(u64, u32)> {
    let config = EncoderConfig {
        sample_rate: 48000,
        channels: 2,
        quality: Quality::High,
        mtu: 1011,
        bits_per_sample: bits,
        abr,
        peer,
    };
    if !kind.available() {
        eprintln!("{kind} is not built in: not tested");
        return None;
    }
    let mut encoder = codec::create(kind, &config).unwrap();
    assert_eq!(encoder.abr_active(), abr, "{kind}");
    let mut packetizer = Packetizer::new(encoder.packet_rules(), config.mtu, config.sample_rate);
    let per_encode = encoder.pcm_frames_per_encode();
    let step = encoder.pcm_frames_per_codec_frame() as u32;
    let samples: Vec<i32> = (0..per_encode * 2).map(|i| ((i as f64 * 0.05).sin() * 1e8) as i32).collect();
    let pcm16: Vec<i16> = samples.iter().map(|&s| (s >> 16) as i16).collect();
    let mut out = vec![0u8; encoder.max_output_bytes().max(4096)];
    let mut timestamp = 0u32;
    let mut packets = 0u32;
    let mut round = |n: usize| {
        for i in 0..n {
            let pcm = match encoder.pcm_format() {
                PcmFormat::I16 => Pcm::I16(&pcm16),
                PcmFormat::I32 => Pcm::I32(&samples),
            };
            let e = encoder.encode(pcm, &mut out).unwrap();
            if e.bytes > 0 {
                packets += packetizer.push(&out[..e.bytes], e.frames, timestamp, &mut |p| {
                    assert!(p.len > 0);
                });
                timestamp = timestamp.wrapping_add(e.frames * step);
            }
            if i % 4 == 3 {
                packets += packetizer.end_round(&mut |_| {});
            }
            if abr {
                encoder.abr_adjust(if (i / 50) % 2 == 0 { 64 } else { 0 });
            }
        }
    };
    round(20);
    let allocations = allocations_in(|| round(encodes));
    let c = packetizer.continuation(timestamp);
    assert!(c.timestamp > 0);
    Some((allocations, packets))
}

#[test]
fn sbc_frames_and_packets_do_not_allocate() {
    // The count sees an allocation on this thread
    assert_eq!(allocations_in(|| drop(std::hint::black_box(vec![0u8; 16]))), 1);
    let (allocations, packets) = encode_and_pack(CodecKind::Sbc, 16, 400).unwrap();
    assert_eq!(allocations, 0, "allocations in 400 SBC frames");
    assert!(packets > 50, "{packets} packets");
}

#[test]
fn sbc_under_abr_with_the_sinks_range_does_not_allocate() {
    // The family part of the setup is read when the encoder is created;
    // the bitpool then moves within the sink's range without allocating
    let peer = PeerParams::with(codec::peer::SbcPeer { min_bitpool: 2, max_bitpool: 53, ..Default::default() });
    let (allocations, packets) = encode_and_pack_with(CodecKind::Sbc, 16, 400, true, peer).unwrap();
    assert_eq!(allocations, 0, "allocations in 400 SBC frames under ABR");
    assert!(packets > 50, "{packets} packets");
}

#[test]
fn lhdcv5_frames_and_packets_do_not_allocate() {
    // A codec whose packet rules keep state (the sequence number)
    if let Some((allocations, packets)) = encode_and_pack(CodecKind::LhdcV5, 24, 400) {
        assert_eq!(allocations, 0, "allocations in 400 LHDC V5 encodes");
        assert!(packets > 50, "{packets} packets");
    }
}

#[test]
fn ssc_frames_and_packets_do_not_allocate() {
    // A codec whose packet rules keep state (the packet count)
    if let Some((allocations, packets)) = encode_and_pack(CodecKind::Ssc, 16, 400) {
        assert_eq!(allocations, 0, "allocations in 400 SSC encodes");
        assert!(packets > 50, "{packets} packets");
    }
}
