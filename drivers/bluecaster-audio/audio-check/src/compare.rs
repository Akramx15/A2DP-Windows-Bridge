//! Bit-perfect or not: plays a known pattern and compares it, frame by
//! frame, with what the private device hands out or the microphone records.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

use audio_driver_proto::{FLAG_END, FLAG_PROTECTED};

use crate::reader::{Packet, Recorder};
use crate::wasapi::{self, Capture, Format, Options, Render, now};
use crate::{Outcome, at};

/// Frame `n` of the pattern as signed samples of `bits` bits: a counter and
/// a scrambled counter, so that a lost, repeated or changed frame shows
fn pattern(n: u32, bits: u32) -> [i32; 2] {
    let scrambled = (n ^ 0x5A5A_5A5A).wrapping_mul(0x9E37_79B1);
    [(n + 1) << (32 - bits), scrambled].map(|v| v.cast_signed() >> (32 - bits))
}

/// Writes a sample of `valid` bits in the client's format
fn put(out: &mut [u8], sample: i32, valid: u16, format: &Format) {
    if format.float {
        let scale = f64::from(1u32 << (valid - 1));
        out.copy_from_slice(&((f64::from(sample) / scale) as f32).to_le_bytes());
    } else {
        // The valid bits are at the top of the container
        let bytes = (sample << (32 - valid)).to_le_bytes();
        out.copy_from_slice(&bytes[4 - out.len()..]);
    }
}

/// The samples of a frame the driver handed out, `valid` bits each
fn get(frame: &[u8], container: u16, valid: u16) -> [i32; 2] {
    let width = usize::from(container / 8);
    std::array::from_fn(|channel| {
        let mut bytes = [0; 4];
        bytes[4 - width..].copy_from_slice(&frame[channel * width..][..width]);
        i32::from_le_bytes(bytes) >> (32 - valid)
    })
}

/// Middle, 99th percentile and largest of some times, in ms
fn spread(mut times: Vec<u64>) -> String {
    times.sort_unstable();
    let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize] as f64 / 1e4;
    if times.is_empty() { "none".into() } else { format!("{:.3} / {:.3} / {:.3} ms", at(0.5), at(0.99), at(1.0)) }
}

/// What was played
struct Played {
    /// Frame number at the start of each write, and when it was handed over
    writes: Vec<(u32, u64)>,
    /// Frames of the pattern
    total: u32,
    /// Bits of a sample the format carries, and those the pattern uses
    valid: u16,
    bits: u32,
}

/// The driver's own way out: the private device.
///
/// `headroom`: how many bits below full scale the pattern stays.
/// `pause`: stop halfway for a moment and go on without a reset.
pub fn compare(options: &Options, seconds: u32, headroom: u32, pause: bool) -> Outcome {
    let recorder = Recorder::start(16)?;
    let played = play_pattern(options, seconds, headroom, pause)?;
    let packets = recorder.finish()?;
    examine(&packets, &played.writes, played.total, played.valid, played.bits)
}

/// The cable: what another app records from the microphone, in the same mode
/// and format
pub fn through_the_cable(options: &Options, seconds: u32, headroom: u32) -> Outcome {
    let stop = Arc::new(AtomicBool::new(false));
    let (started, ready) = std::sync::mpsc::channel();
    let (on_stop, on_options) = (stop.clone(), *options);
    let thread = std::thread::spawn(move || record(&on_options, &on_stop, &started));
    let played = match ready.recv() {
        Ok(()) => play_pattern(options, seconds, headroom, false),
        // record() returned early and says why
        Err(_) => Err("no recording".into()),
    };
    stop.store(true, Ordering::Release);
    let recorded = thread.join().map_err(|_| "the recording thread panicked")??;
    examine_recording(&recorded, &played?, &options.format)
}

/// What the microphone delivered
#[derive(Default)]
struct Recorded {
    audio: Vec<u8>,
    /// Where each piece begins in `audio`, and when it arrived
    arrivals: Vec<(usize, u64)>,
    /// How often Windows said that audio is missing
    breaks: usize,
}

fn record(options: &Options, stop: &AtomicBool, started: &Sender<()>) -> Result<Recorded, String> {
    let stream = at("opening the recording", Capture::open(&wasapi::microphone()?, options))?;
    at("start of the recording", stream.start())?;
    let _ = started.send(());
    let mut recorded = Recorded::default();
    while !stop.load(Ordering::Acquire) {
        if !stream.wait() {
            return Err("no event for the recording for a second".into());
        }
        let time = now();
        let read = stream.read(|audio, lost| {
            // The first piece always counts as a break
            recorded.breaks += usize::from(lost && !recorded.arrivals.is_empty());
            recorded.arrivals.push((recorded.audio.len(), time));
            recorded.audio.extend_from_slice(audio);
        });
        at("reading the recording", read)?;
    }
    Ok(recorded)
}

fn examine_recording(recorded: &Recorded, played: &Played, format: &Format) -> Outcome {
    let block = format.block();
    let want = |n| pattern(n, played.bits);
    let frames: Vec<[i32; 2]> = recorded.audio.chunks_exact(block).map(|f| read(f, format, played.valid)).collect();
    let first = frames.iter().position(|f| *f == want(0)).ok_or("the pattern does not start in the recording")?;
    let before = frames[..first].iter().filter(|f| **f != [0; 2]).count();
    let pattern = &frames[first..];
    let compared = pattern.len().min(played.total as usize);
    let wrong = (0..compared).filter(|&n| pattern[n] != want(n as u32)).count();
    if let Some(n) = (0..compared).find(|&n| pattern[n] != want(n as u32)) {
        println!("first difference: frame {n} is {:X?}, not {:X?}", pattern[n], want(n as u32));
    }
    // From the write that contains a frame to the arrival of the piece that
    // contains it
    let delay = played.writes.iter().filter_map(|&(frame, written)| {
        let byte = (first + frame as usize) * block;
        let piece = recorded.arrivals.partition_point(|a| a.0 <= byte).checked_sub(1)?;
        (byte < recorded.audio.len()).then(|| recorded.arrivals[piece].1.saturating_sub(written))
    });
    println!("write to recording: {} (median / 99 % / largest)", spread(delay.collect()));
    println!("breaks Windows reported: {}", recorded.breaks);
    println!("compared {compared} of {} frames: {wrong} differ", played.total);
    if before > 0 {
        println!("{before} frames of something else came first");
    }
    if compared < played.total as usize || wrong > 0 || before > 0 || recorded.breaks > 0 {
        return Err("not bit-perfect".into());
    }
    println!("PASS: bit-perfect");
    Ok(())
}

/// The samples of a frame in the client's format, `valid` bits each
fn read(frame: &[u8], format: &Format, valid: u16) -> [i32; 2] {
    if !format.float {
        return get(frame, format.container, valid);
    }
    std::array::from_fn(|channel| {
        let sample = f32::from_le_bytes(std::array::from_fn(|i| frame[channel * 4 + i]));
        (f64::from(sample) * f64::from(1u32 << (valid - 1))).round() as i32
    })
}

fn play_pattern(options: &Options, seconds: u32, headroom: u32, mut pause: bool) -> Result<Played, String> {
    let device = wasapi::speaker()?;
    at("volume", wasapi::full_volume(&device))?;
    let stream = at("opening the stream", Render::open(&device, options))?;
    if !options.exclusive {
        let (level, muted) = at("volume", stream.full_volume())?;
        if level != 1.0 || muted {
            println!("the stream's volume was {level:.2}, muted: {muted}");
        }
    }
    // 24 bits survive the engine's 32-bit float
    let valid = if options.format.float { 24 } else { options.format.valid };
    let bits = u32::from(valid) - headroom;
    let total = options.format.rate * seconds;
    let mut next = 0;
    let mut writes: Vec<(u32, u64)> = Vec::new();
    let mut write = |frames: u32| {
        let first = next;
        let result = stream.write(frames, |data| {
            for frame in data.chunks_exact_mut(options.format.block()) {
                let samples = if next < total { pattern(next, bits) } else { [0; 2] };
                next += 1;
                let (left, right) = frame.split_at_mut(frame.len() / 2);
                put(left, samples[0], valid, &options.format);
                put(right, samples[1], valid, &options.format);
            }
            if first < total {
                writes.push((first, now()));
            }
        });
        at("write", result).map(|()| next)
    };
    write(stream.buffer)?;
    at("start", stream.start())?;
    // A bit of silence at the end, so that the pattern's end is out
    let end = total + options.format.rate / 2;
    let (mut written, mut peak) = (0, 0.0f32);
    while written < end {
        if !stream.wait() {
            return Err("no event for a second".into());
        }
        written = write(at("padding", stream.room())?)?;
        if pause && written > total / 2 {
            pause = false;
            at("stop", stream.stop())?;
            std::thread::sleep(std::time::Duration::from_millis(300));
            at("start", stream.start())?;
        }
        if !options.exclusive && written > total / 2 && peak == 0.0 {
            peak = at("peak", wasapi::peak(&device))?;
        }
    }
    if !options.exclusive {
        println!("engine's peak meter halfway: {peak:.3}");
    }
    at("stop", stream.stop())?;
    drop(stream);
    std::thread::sleep(std::time::Duration::from_millis(100));
    Ok(Played { writes, total, valid, bits })
}

fn examine(packets: &[Packet], writes: &[(u32, u64)], total: u32, valid: u16, bits: u32) -> Outcome {
    let first = packets.first().ok_or("the driver handed out nothing")?;
    let f = first.header.format;
    println!(
        "driver: {} reads ({} copy-protected) from position {}, stream {}, {} Hz {}/{}, {} channels",
        packets.len(),
        packets.iter().filter(|p| p.header.flags & FLAG_PROTECTED != 0).count(),
        first.header.position,
        first.header.stream,
        f.sample_rate,
        f.valid_bits,
        f.container_bits,
        f.channels
    );
    // A device with more bits than the source has the samples at the top
    let shift = u32::from(f.valid_bits.saturating_sub(valid));
    let (mut expected, mut gaps, mut ended) = (first.header.position, 0, false);
    // The pattern's next frame; None until its first frame appeared
    let mut n: Option<u32> = None;
    let (mut wrong, mut largest, mut skipped) = (0u32, 0, 0u32);
    let mut wake = Vec::new();
    let mut delay = Vec::new();
    let mut writes = writes.iter().peekable();
    for packet in packets {
        let h = &packet.header;
        if h.stream != first.header.stream || h.format != f {
            return Err("another stream in between".into());
        }
        if h.flags & FLAG_END != 0 {
            ended = true;
            continue;
        }
        if h.position != expected {
            if gaps == 0 {
                println!("first gap: position {} where {expected} was due", h.position);
            }
            gaps += 1;
            // Go on comparing behind the gap
            n = n.map(|n| n.wrapping_add(h.position.wrapping_sub(expected) as u32));
        }
        expected = h.position + (packet.audio.len() / f.block()) as u64;
        wake.push(packet.arrived.saturating_sub(wasapi::to_hns(h.written)));
        for frame in packet.audio.chunks_exact(f.block()) {
            let got = get(frame, f.container_bits, f.valid_bits);
            let want = |n| pattern(n, bits).map(|v| v << shift);
            let Some(at) = n else {
                if got == want(0) {
                    n = Some(1);
                } else if got != [0; 2] {
                    if skipped == 0 {
                        println!("before the pattern: {got:X?} in the read at position {}", h.position);
                    }
                    skipped += 1;
                }
                continue;
            };
            if at >= total {
                continue;
            }
            // The frame that starts a write: how long it took to get here
            while writes.next_if(|w| w.0 < at).is_some() {}
            if let Some(w) = writes.next_if(|w| w.0 == at) {
                delay.push(packet.arrived.saturating_sub(w.1));
            }
            if got != want(at) {
                if wrong == 0 {
                    println!("first difference: frame {at} is {got:X?}, not {:X?} (read at {})", want(at), h.position);
                }
                wrong += 1;
                for (g, w) in got.iter().zip(want(at)) {
                    largest = largest.max(g.abs_diff(w));
                }
            }
            n = Some(at + 1);
        }
    }
    println!("position gaps: {gaps}, end of stream seen: {ended}");
    println!("driver to reader: {} (median / 99 % / largest)", spread(wake));
    println!("write to reader: {} (median / 99 % / largest)", spread(delay));
    let compared = n.unwrap_or(0);
    println!("compared {compared} of {total} frames: {wrong} differ, by at most {largest} steps");
    if skipped > 0 {
        println!("{skipped} frames of something else came first");
    }
    if compared < total || wrong > 0 || gaps > 0 || skipped > 0 || !ended {
        return Err("not bit-perfect".into());
    }
    println!("PASS: bit-perfect");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_survive_every_container() {
        for (valid, container) in [(16, 16), (24, 24), (24, 32), (32, 32)] {
            let format = Format { rate: 48_000, container, valid, float: false };
            for n in [0, 1, 77, 40_000, 9_000_000] {
                let samples = pattern(n, u32::from(valid));
                let mut frame = vec![0; format.block()];
                let (left, right) = frame.split_at_mut(format.block() / 2);
                put(left, samples[0], valid, &format);
                put(right, samples[1], valid, &format);
                assert_eq!(get(&frame, container, valid), samples);
            }
        }
    }

    /// A recording of the pattern in pieces of 480 frames, after some silence
    fn recording(format: &Format, valid: u16, bits: u32, total: u32) -> Recorded {
        let mut audio = vec![0; 1000 * format.block()];
        for n in 0..total {
            for sample in pattern(n, bits) {
                let from = audio.len();
                audio.resize(from + format.block() / 2, 0);
                put(&mut audio[from..], sample, valid, format);
            }
        }
        let piece = 480 * format.block();
        let arrivals = (0..audio.len().div_ceil(piece)).map(|i| (i * piece, 100_000 * i as u64)).collect();
        Recorded { audio, arrivals, breaks: 0 }
    }

    #[test]
    fn a_recording_is_judged_frame_by_frame() {
        for format in [
            Format { rate: 48_000, container: 32, valid: 24, float: false },
            Format { rate: 48_000, container: 16, valid: 16, float: false },
            Format { rate: 48_000, container: 32, valid: 32, float: true },
        ] {
            let valid = if format.float { 24 } else { format.valid };
            let played = Played { writes: vec![(0, 0), (480, 0)], total: 4000, valid, bits: u32::from(valid) - 2 };
            let good = || recording(&format, valid, played.bits, played.total);
            assert_eq!(examine_recording(&good(), &played, &format), Ok(()));

            let mut changed = good();
            changed.audio[(1000 + 2000) * format.block() + 1] ^= 0x10;
            assert!(examine_recording(&changed, &played, &format).is_err());

            let mut lost = good();
            lost.audio.drain(3000 * format.block()..3001 * format.block());
            assert!(examine_recording(&lost, &played, &format).is_err());

            let mut short = good();
            short.audio.truncate(3000 * format.block());
            assert!(examine_recording(&short, &played, &format).is_err());

            let mut broken = good();
            broken.breaks = 1;
            assert!(examine_recording(&broken, &played, &format).is_err());
        }
    }

    #[test]
    fn the_pattern_stays_in_its_headroom() {
        for n in 0..100_000 {
            assert!(pattern(n, 22).iter().all(|v| (-(1 << 21)..1 << 21).contains(v)));
        }
    }
}
