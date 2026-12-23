//! The output mapping: which channels of the sound make up each output, with
//! gain and polarity, and how much later the output gets them. In the
//! processing chain (crate chain-api) it comes after the spatial slot and
//! before the fan-out, and holds the only delay the shared part has.
//!
//! Plain data. Today two places carry it out: the fan-out the delay
//! ([`crate::fanout`]), and each output's encode thread the channels, as a
//! [`Pick`] ([`OutputMap::pick`]). A mapping that is no [`Pick`] has nobody
//! to carry it out yet, nor has the polarity.

use pipeline::channels::Pick;
use speaker_layout::MAX_INPUT;

/// One channel of an output: a mix of the sound's channels
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelFeed {
    /// The gain of each channel of the sound
    pub gains: [f32; MAX_INPUT],
    /// Polarity inverted
    pub inverted: bool,
}

impl ChannelFeed {
    pub const SILENT: ChannelFeed = ChannelFeed { gains: [0.0; MAX_INPUT], inverted: false };

    /// These channels of the sound, each at its gain (one past
    /// [`MAX_INPUT`] is ignored)
    pub fn mix(channels: &[(usize, f32)]) -> ChannelFeed {
        let mut feed = ChannelFeed::SILENT;
        for &(c, gain) in channels {
            if let Some(g) = feed.gains.get_mut(c) {
                *g = gain;
            }
        }
        feed
    }

    /// One channel of the sound as it is
    pub fn of(channel: usize) -> ChannelFeed {
        ChannelFeed::mix(&[(channel, 1.0)])
    }
}

/// What one output gets of the sound, and when
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputMap {
    feeds: [ChannelFeed; MAX_INPUT],
    channels: usize,
    /// It is to play this much later than the reported delays say (us;
    /// negative: sooner): a pair's shift, the developer offset
    pub offset_us: i32,
    /// The alignment delay (us): how much later it gets the audio, as
    /// [`crate::added_delays`] calculates it from the delays that all
    /// outputs report and their offsets
    pub delay_us: u32,
}

impl OutputMap {
    /// An output with these channels (at most [`MAX_INPUT`]), no offset and
    /// no delay
    pub fn new(feeds: &[ChannelFeed]) -> OutputMap {
        let channels = feeds.len().min(MAX_INPUT);
        let mut all = [ChannelFeed::SILENT; MAX_INPUT];
        all[..channels].copy_from_slice(&feeds[..channels]);
        OutputMap { feeds: all, channels, offset_us: 0, delay_us: 0 }
    }

    /// The first `channels` of the sound as they are
    pub fn through(channels: usize) -> OutputMap {
        let feeds: [ChannelFeed; MAX_INPUT] = std::array::from_fn(ChannelFeed::of);
        OutputMap::new(&feeds[..channels.min(MAX_INPUT)])
    }

    /// The same channels, `offset_us` later
    pub fn with_offset_us(self, offset_us: i32) -> OutputMap {
        OutputMap { offset_us, ..self }
    }

    /// What makes each of its channels
    pub fn feeds(&self) -> &[ChannelFeed] {
        &self.feeds[..self.channels]
    }

    /// The [`Pick`] that plays its channels; None: no pick does
    pub fn pick(&self) -> Option<Pick> {
        [Pick::Stereo, Pick::Left, Pick::Right, Pick::Mono]
            .into_iter()
            .find(|&p| OutputMap::from(p).feeds() == self.feeds())
    }
}

/// A stereo output that plays `pick` of a stereo sound
impl From<Pick> for OutputMap {
    fn from(pick: Pick) -> OutputMap {
        let both = |feed| OutputMap::new(&[feed, feed]);
        match pick {
            Pick::Stereo => OutputMap::through(2),
            Pick::Left => both(ChannelFeed::of(0)),
            Pick::Right => both(ChannelFeed::of(1)),
            Pick::Mono => both(ChannelFeed::mix(&[(0, 0.5), (1, 0.5)])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mapping says what the encode threads' pick does
    #[test]
    fn a_pick_is_a_mapping_and_back() {
        for pick in [Pick::Stereo, Pick::Left, Pick::Right, Pick::Mono] {
            let map = OutputMap::from(pick);
            assert_eq!(map.with_offset_us(500).pick(), Some(pick));
            let sound = [1000i32, -300];
            let mut played = sound;
            pick.apply(&mut played);
            let mapped: Vec<i32> = map
                .feeds()
                .iter()
                .map(|f| sound.iter().zip(f.gains).map(|(&s, g)| s as f32 * g).sum::<f32>() as i32)
                .collect();
            assert_eq!(mapped, played, "{pick:?}");
        }
    }

    #[test]
    fn other_mappings_are_no_pick() {
        assert_eq!(OutputMap::through(6).pick(), None);
        assert_eq!(OutputMap::new(&[ChannelFeed::of(1), ChannelFeed::of(0)]).pick(), None);
        let inverted = ChannelFeed { inverted: true, ..ChannelFeed::of(0) };
        assert_eq!(OutputMap::new(&[inverted, inverted]).pick(), None);
        // Past the channels there are: silent, or left out
        assert_eq!(ChannelFeed::of(MAX_INPUT), ChannelFeed::SILENT);
        assert_eq!(OutputMap::through(MAX_INPUT + 1).feeds().len(), MAX_INPUT);
    }
}
