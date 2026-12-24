//! Fills the buffers of a device that asks for audio (Core Audio calls back
//! for each one) from a source that is read in blocks at the stream's own
//! rate. Nothing here blocks or allocates once made: it runs on the device's
//! real-time thread.

use crate::clock::FractionalResampler;

/// Output frames made at once
const CHUNK: usize = 256;

/// Reads `C`-channel i16 frames at one rate and writes f32 frames at the
/// device's. At equal rates the samples pass unchanged. Otherwise they are
/// interpolated without a low-pass filter, which leaves faint images (or
/// aliases) near the top of the band.
pub(crate) struct Puller<const C: usize> {
    /// Source frames per device frame
    step: f64,
    resampler: FractionalResampler<C>,
    /// The source's block being read, and the next frame in it
    block: Vec<[i16; C]>,
    at: usize,
    out: Vec<[i16; C]>,
}

impl<const C: usize> Puller<C> {
    /// From a source at `rate` to a device at `device_rate`. The source is
    /// read 5 ms at a time.
    pub fn new(rate: u32, device_rate: u32) -> Puller<C> {
        let block = (rate as usize / 200).max(1);
        Puller {
            step: f64::from(rate) / f64::from(device_rate.max(1)),
            resampler: FractionalResampler::new(),
            block: vec![[0; C]; block],
            at: block,
            out: vec![[0; C]; CHUNK],
        }
    }

    /// Fills `data`, interleaved frames of `channels`. `source` fills all of
    /// the block it is given.
    pub fn fill(&mut self, data: &mut [f32], channels: usize, mut source: impl FnMut(&mut [[i16; C]])) {
        let channels = channels.max(1);
        let Puller { step, resampler, block, at, out } = self;
        for chunk in data.chunks_mut(CHUNK * channels) {
            let out = &mut out[..chunk.len() / channels];
            resampler.process(*step, out, || {
                if *at == block.len() {
                    source(block);
                    *at = 0;
                }
                *at += 1;
                Some(block[*at - 1])
            });
            for (frame, o) in chunk.chunks_exact_mut(channels).zip(out.iter()) {
                place([o[0], o[C - 1]].map(|s| f32::from(s) / 32768.0), frame);
            }
        }
    }
}

/// One device frame from left and right: they go to the first two channels,
/// a single channel gets their mean, the rest stay silent
pub(crate) fn place([l, r]: [f32; 2], frame: &mut [f32]) {
    match frame {
        [] => {}
        [mono] => *mono = (l + r) * 0.5,
        [left, right, rest @ ..] => {
            *left = l;
            *right = r;
            rest.fill(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drift::Primed;
    use crate::render::{feed_voice, pcm_channel};

    #[test]
    fn equal_rates_pass_the_samples_unchanged_to_the_front_pair() {
        let mut p = Puller::<2>::new(48_000, 48_000);
        let mut n = 0i16;
        let mut data = vec![1.0f32; 700 * 4];
        p.fill(&mut data, 4, |block| {
            for f in block {
                n += 1;
                *f = [n, -n];
            }
        });
        for (i, f) in data.as_chunks::<4>().0.iter().enumerate() {
            let v = (i + 1) as f32 / 32768.0;
            assert_eq!(*f, [v, -v, 0.0, 0.0], "frame {i}");
        }
    }

    #[test]
    fn one_channel_gets_the_mean() {
        let mut frame = [9.0];
        place([0.5, -0.25], &mut frame);
        assert_eq!(frame, [0.125]);
        place([0.5, -0.25], &mut []);
    }

    #[test]
    fn another_rate_keeps_the_pitch_and_the_level() {
        for (rate, device_rate) in [(16_000u32, 48_000u32), (48_000, 44_100)] {
            let tone = |t: f64| 0.5 * (std::f64::consts::TAU * 440.0 * t).sin();
            let mut p = Puller::<1>::new(rate, device_rate);
            let mut n = 0u32;
            let mut data = vec![0.0f32; device_rate as usize / 10 * 2];
            // Callbacks of an odd size
            for part in data.chunks_mut(2 * 471) {
                p.fill(part, 2, |block| {
                    for f in block {
                        *f = [(tone(f64::from(n) / f64::from(rate)) * 32768.0).round() as i16];
                        n += 1;
                    }
                });
            }
            // The frames before the second source frame have no true past to
            // interpolate from
            for (i, f) in data.as_chunks::<2>().0.iter().enumerate().skip(3) {
                let want = tone(i as f64 / f64::from(device_rate));
                assert_eq!(f[0], f[1]);
                assert!((f64::from(f[0]) - want).abs() < 0.002, "{rate} to {device_rate}, frame {i}: {} {want}", f[0]);
            }
        }
    }

    #[test]
    fn the_microphone_plays_through_callbacks_at_the_device_rate() {
        // 16 kHz in 7.5 ms packets, prefill 40 ms; 48 kHz callbacks of 10 ms
        let (mut producer, mut queue) = pcm_channel(4000);
        let mut primed = Primed::new(16_000, 640, 160);
        let mut p = Puller::<1>::new(16_000, 48_000);
        let mut data = vec![0.0f32; 480 * 2];
        let mut credit = 0;
        for i in 0..1000 {
            credit += 160;
            while credit >= 120 {
                credit -= 120;
                assert_eq!(producer.push(&[8192; 120]), 120);
            }
            p.fill(&mut data, 2, |block| feed_voice(&mut primed, &mut queue, block.as_flattened_mut()));
            assert!(i < 8 || data.iter().all(|&s| s == 0.25), "callback {i}");
        }
        let s = queue.stats();
        assert_eq!((s.underruns, s.overflow), (0, 0), "{s:?}");
        // All of the 160 000 source frames were asked for, within a block
        let read = s.frames_written + s.silence_frames;
        assert!((160_000..=160_080).contains(&read), "{s:?}");
    }
}
