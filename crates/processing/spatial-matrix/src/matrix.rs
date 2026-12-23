//! The matrix alone: the module of the spatial slot. It knows the source's
//! speakers and those it makes, and none of the outputs' levels, delays,
//! polarity, equalizers or crossover.

use chain_api::{ChannelLayout, SpatialModule, Stage, StageInfo};
use speaker_layout::{LANES, MAX_INPUT, MINUS_3DB};

use crate::lane_map::LaneMap;
use crate::{Matrix, Outputs, back_center_inputs, input_columns};

/// The matrix for one source format and the lanes it makes. Its parameters
/// are the coefficients ([`crate::source_matrix`]).
pub struct MatrixStage {
    channels: usize,
    mask: u32,
    outputs: Outputs,
    columns: [Option<usize>; MAX_INPUT],
    /// The input channels that are the back centre speaker
    back_center: [bool; MAX_INPUT],
    /// Per lane, the gain of each interleaved input channel
    gains: [[f32; MAX_INPUT]; LANES],
}

impl MatrixStage {
    /// For a source of `channels` with the speakers of `mask`. Silent until
    /// its first coefficients.
    pub fn new(channels: usize, mask: u32, outputs: Outputs) -> MatrixStage {
        MatrixStage {
            channels,
            mask,
            outputs,
            columns: input_columns(channels, mask),
            back_center: back_center_inputs(channels, mask),
            gains: [[0.0; MAX_INPUT]; LANES],
        }
    }

    /// The first lane is the first input and the second the second (a mono
    /// source's only one), after the outputs' gains (`map`)
    pub(crate) fn keeps_the_fronts(&self, map: &LaneMap) -> bool {
        let right = 1.min(self.channels.saturating_sub(1));
        [0, right]
            .iter()
            .zip(&map.over(&self.gains))
            .all(|(&from, lane)| lane.iter().enumerate().all(|(i, &g)| g == if i == from { 1.0 } else { 0.0 }))
    }

    /// The lanes of one input frame (its channels, interleaved order)
    #[inline]
    pub(crate) fn frame(&self, ch: &[f32]) -> [f32; LANES] {
        std::array::from_fn(|lane| ch.iter().zip(&self.gains[lane]).map(|(x, g)| x * g).sum())
    }
}

impl Stage for MatrixStage {
    type Params = Matrix;

    fn info(&self) -> StageInfo {
        StageInfo {
            input: ChannelLayout::from_mask(self.channels, self.mask),
            output: self.outputs.layout(),
            delay_us: 0,
        }
    }

    fn set(&mut self, m: &Matrix) {
        for (lane, row) in self.gains.iter_mut().zip(m) {
            for ((g, col), back_center) in lane.iter_mut().zip(&self.columns).zip(self.back_center) {
                *g = if back_center { MINUS_3DB * (row[4] + row[5]) } else { col.map_or(0.0, |c| row[c]) };
            }
        }
    }

    /// It holds no audio
    fn reset(&mut self) {}
}

impl SpatialModule for MatrixStage {
    fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let channels = self.channels.clamp(1, MAX_INPUT);
        for (ch, out) in input.chunks_exact(channels).zip(output.as_chunks_mut::<LANES>().0) {
            *out = self.frame(ch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MixHandle, MixSettings, Mixer, source_matrix};

    #[test]
    fn the_slot_gets_what_the_mixer_makes_frame_by_frame() {
        let mut s = MixSettings { surround_db: -2.0, ..MixSettings::default() };
        s.mute_in[1] = true;
        let mut stage = MatrixStage::new(6, 0x60f, Outputs::Surround);
        stage.set(&source_matrix(6, 0x60f, Outputs::Surround, &s));
        let handle = MixHandle::default();
        handle.set(s);
        let mixer = Mixer::new(handle, 6, 0x60f, Outputs::Surround, 48_000);
        let input: Vec<f32> = (0..6 * 64).map(|i| (i * 37 % 101) as f32 / 101.0 - 0.5).collect();
        let mut out = vec![9.0; LANES * 64];
        stage.process(&input, &mut out);
        for (ch, got) in input.as_chunks::<6>().0.iter().zip(out.as_chunks::<LANES>().0) {
            assert_eq!(*got, mixer.apply(ch));
        }
    }

    #[test]
    fn it_names_its_channels() {
        use speaker_layout::speaker::*;
        let info = MatrixStage::new(6, 0x3f, Outputs::Surround).info();
        assert_eq!(info.input, ChannelLayout::from_mask(6, 0x3f));
        assert_eq!(
            info.output.speakers(),
            [FRONT_LEFT, FRONT_RIGHT, BACK_LEFT, BACK_RIGHT, FRONT_CENTER, LOW_FREQUENCY]
        );
        assert_eq!(info.delay_us, 0);
        // Two outputs: the other lanes play nowhere
        assert_eq!(Outputs::Front.layout().speakers(), [FRONT_LEFT, FRONT_RIGHT, 0, 0, 0, 0]);
    }
}
