//! The outputs' delays and polarity. **This part moves to the output
//! mapping** (crate multi-output) once the mapping runs in the encode paths:
//! in the processing chain a spatial module knows no outputs and holds no
//! audio back for them. Until then it is a part of its own here, between
//! the stereo width and the crossover (the delay) and after the crossover
//! (the polarity), where the mixer has always applied them.
//!
//! What differs from the mapping's delay: each lane has its own, also the
//! two lanes of one output, and it is a fraction of a sample, interpolated.

use speaker_layout::LANES;

use crate::{MAX_DELAY_MS, MixSettings};

pub(crate) struct DelayPolarity {
    rate: f32,
    /// Per lane: delay in samples, polarity
    delay: [f32; LANES],
    sign: [f32; LANES],
    /// Per lane, the delay line (capacity `cap`), written at `pos`
    lines: [Vec<f32>; LANES],
    pos: usize,
    cap: usize,
}

impl DelayPolarity {
    /// At `rate` (Hz), nothing delayed or inverted. Allocates.
    pub(crate) fn new(rate: u32) -> DelayPolarity {
        let cap = (f64::from(MAX_DELAY_MS) / 1000.0 * f64::from(rate.max(1))).ceil() as usize + 2;
        DelayPolarity {
            rate: rate.max(1) as f32,
            delay: [0.0; LANES],
            sign: [1.0; LANES],
            lines: std::array::from_fn(|_| vec![0.0; cap]),
            pos: 0,
            cap,
        }
    }

    pub(crate) fn set(&mut self, s: &MixSettings) {
        for l in 0..LANES {
            self.delay[l] = (s.delay_ms[l] / 1000.0 * self.rate).min((self.cap - 2) as f32);
            self.sign[l] = if s.invert[l] { -1.0 } else { 1.0 };
        }
    }

    /// The first two lanes are neither delayed nor inverted
    pub(crate) fn keeps_the_fronts(&self) -> bool {
        self.delay[..2] == [0.0; 2] && self.sign[..2] == [1.0; 2]
    }

    /// The delays over one frame of lanes, in place
    #[inline]
    pub(crate) fn delay(&mut self, s: &mut [f32; LANES]) {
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

    /// The polarity of one frame of lanes, in place
    #[inline]
    pub(crate) fn polarity(&self, s: &mut [f32; LANES]) {
        for (x, sign) in s.iter_mut().zip(self.sign) {
            *x *= sign;
        }
    }

    /// Drops the delayed audio
    pub(crate) fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.pos = 0;
    }
}
