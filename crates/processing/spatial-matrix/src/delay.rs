//! The outputs' delays that the user sets. They belong to the output
//! mapping, as in the processing chain a spatial module holds no audio back
//! for the outputs. They are still a part of their own here, between the
//! stereo width and the crossover, where the mixer has always applied them.
//!
//! What differs from the mapping's delay (`chain_api::OutputMap`): each lane
//! has its own, also the two lanes of one output, and it is a fraction of a
//! sample, interpolated.

use speaker_layout::LANES;

use crate::{MAX_DELAY_MS, MixSettings};

pub(crate) struct Delays {
    rate: f32,
    /// Per lane: delay in samples
    delay: [f32; LANES],
    /// Per lane, the delay line (capacity `cap`), written at `pos`
    lines: [Vec<f32>; LANES],
    pos: usize,
    cap: usize,
}

impl Delays {
    /// At `rate` (Hz), nothing delayed. Allocates.
    pub(crate) fn new(rate: u32) -> Delays {
        let cap = (f64::from(MAX_DELAY_MS) / 1000.0 * f64::from(rate.max(1))).ceil() as usize + 2;
        Delays {
            rate: rate.max(1) as f32,
            delay: [0.0; LANES],
            lines: std::array::from_fn(|_| vec![0.0; cap]),
            pos: 0,
            cap,
        }
    }

    pub(crate) fn set(&mut self, s: &MixSettings) {
        for (d, ms) in self.delay.iter_mut().zip(s.delay_ms) {
            *d = (ms / 1000.0 * self.rate).min((self.cap - 2) as f32);
        }
    }

    /// The first two lanes are not delayed
    pub(crate) fn keeps_the_fronts(&self) -> bool {
        self.delay[..2] == [0.0; 2]
    }

    /// The delays over one frame of lanes, in place
    #[inline]
    pub(crate) fn apply(&mut self, s: &mut [f32; LANES]) {
        let (pos, cap) = (self.pos, self.cap);
        for ((x, line), d) in s.iter_mut().zip(&mut self.lines).zip(self.delay) {
            line[pos] = *x;
            if d > 0.0 {
                let di = d as usize;
                let fr = d - di as f32;
                let a = line[(pos + cap - di) % cap];
                let b = line[(pos + cap - di - 1) % cap];
                *x = a + (b - a) * fr;
            }
        }
        self.pos = (pos + 1) % cap;
    }

    /// Drops the delayed audio
    pub(crate) fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.pos = 0;
    }
}
