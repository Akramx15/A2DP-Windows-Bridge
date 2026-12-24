//! The time a cable counts: the performance counter without the moments in
//! which the cable waited for a program.
//!
//! A sound card's clock runs on whatever happens, so audio is lost whenever
//! a program is late. A cable has no such clock. If a program could not write
//! the next packet in time, or did not fetch the one that would be written
//! over, the time of the whole cable stands still until it has. Both ends
//! count the same time, so their distance does not change, and the cable's
//! delay does not grow.
//!
//! The wait is bounded: a program that hangs costs the other end
//! [`PATIENCE`] once. After that the cable goes on without it.

use crate::PacketClock;

/// How long the cable waits for a program, in ms. Times in which the whole
/// PC stood still do not count.
const PATIENCE: u64 = 100;
/// How many packets in a row a program that was given up has to handle before
/// the cable waits for it again
const TRUST: u32 = 100;
/// The streams' timers look at the time at least every 10 ms. After a longer
/// pause, in ms, the PC itself was held up.
const HELD_UP: u64 = 12;
/// How long a program has to copy a packet after it fetched it, in ms
const COPYING: u64 = 1;

/// Whether the cable waits for one end's program
#[derive(Clone, Copy, Debug)]
struct Trust(u32);

impl Trust {
    fn sign_of_life(&mut self) {
        self.0 = self.0.saturating_add(1);
    }

    fn waits(self) -> bool {
        self.0 >= TRUST
    }
}

/// What the playing end needs next
#[derive(Debug)]
struct Playing {
    clock: PacketClock,
    /// Up to where the audio is there, in bytes. The time stops before the
    /// packet that starts here. None: it does not stop.
    until: Option<u64>,
    /// For a stream whose program does not announce what it writes: when the
    /// driver last looked at the buffer. The time runs on for half a buffer.
    looked: Option<u64>,
    trust: Trust,
}

/// What the recording end needs next
#[derive(Debug)]
struct Recording {
    clock: PacketClock,
    /// How many packets the program has read
    read: u64,
    /// How many it has fetched, and when; it may still be copying the last
    fetched: Option<(u64, u64)>,
    trust: Trust,
}

impl Playing {
    fn limit(&self) -> Option<u64> {
        if let Some(looked) = self.looked {
            let half = u64::from(self.clock.packet_bytes / 2) * self.clock.frequency;
            return Some(looked + half / u64::from(self.clock.bytes_per_sec));
        }
        let packet = self.until? / u64::from(self.clock.packet_bytes);
        self.trust.waits().then(|| self.clock.packet_start(packet))?.map(|start| start.saturating_sub(1))
    }
}

impl Recording {
    /// The packet after the next two to be read would be written over the
    /// first of them.
    fn limit(&self) -> Option<u64> {
        self.trust.waits().then(|| self.clock.packet_start(self.read + 2))?.map(|start| start.saturating_sub(1))
    }
}

/// The time of one cable
#[derive(Debug, Default)]
pub struct Hold {
    /// How long the time has stood still, in counter ticks
    held: u64,
    /// Since when the cable has been waiting
    waiting: Option<u64>,
    /// When the time was last asked for
    seen: u64,
    playing: Option<Playing>,
    recording: Option<Recording>,
}

impl Hold {
    /// The cable's time at the counter value `counter`. It never goes back
    /// if `counter` does not.
    pub fn time(&mut self, counter: u64) -> u64 {
        let clock = self.playing.as_ref().map(|p| p.clock).or(self.recording.as_ref().map(|r| r.clock));
        let quiet = counter.saturating_sub(self.seen);
        self.seen = counter;
        let Some(ms) = clock.map(|c| c.frequency / 1000) else { return counter.saturating_sub(self.held) };
        let held_up = quiet > HELD_UP * ms;
        if let Some(since) = self.waiting.as_mut().filter(|_| held_up) {
            *since += quiet;
        }
        if let Some(recording) = &mut self.recording
            && let Some((packets, at)) = &mut recording.fetched
        {
            if held_up {
                // The program was held up as well, maybe while it copied
                *at = counter;
            } else if counter.saturating_sub(*at) >= COPYING * ms {
                recording.read = *packets;
                recording.fetched = None;
            }
        }
        loop {
            let time = counter.saturating_sub(self.held);
            let (playing, recording) =
                (self.playing.as_ref().and_then(Playing::limit), self.recording.as_ref().and_then(Recording::limit));
            let limit = playing.into_iter().chain(recording).min().filter(|limit| time > *limit);
            let Some(limit) = limit else {
                self.waiting = None;
                return time;
            };
            self.held = counter.saturating_sub(limit);
            if counter.saturating_sub(*self.waiting.get_or_insert(counter)) < PATIENCE * ms {
                return limit;
            }
            // Goes on without the end that did not come
            self.waiting = None;
            if let Some(end) = self.playing.as_mut().filter(|_| playing == Some(limit)) {
                (end.trust, end.looked) = (Trust(0), None);
            }
            if let Some(end) = self.recording.as_mut().filter(|_| recording == Some(limit)) {
                end.trust = Trust(0);
            }
        }
    }

    /// Whether the time stood still when it was last asked for
    pub fn waits(&self) -> bool {
        self.waiting.is_some()
    }

    /// How long the time has stood still, in counter ticks
    pub fn held(&self) -> u64 {
        self.held
    }

    /// A stream plays, whose clock runs in this time. `looked`: the time, if
    /// its program does not announce its packets.
    pub(crate) fn player_starts(&mut self, clock: PacketClock, looked: Option<u64>) {
        self.playing = Some(Playing { clock, until: None, looked, trust: Trust(TRUST) });
    }

    pub(crate) fn player_stops(&mut self) {
        self.playing = None;
    }

    /// The program has written up to byte `written`; `ended`: that was all
    pub(crate) fn wrote(&mut self, written: u64, ended: bool) {
        if let Some(playing) = &mut self.playing {
            playing.trust.sign_of_life();
            playing.until = (!ended).then_some(written);
        }
    }

    /// The driver looked at the buffer at `time`.
    pub(crate) fn looked(&mut self, time: u64) {
        if let Some(looked) = self.playing.as_mut().and_then(|p| p.looked.as_mut()) {
            *looked = time;
        }
    }

    /// A stream with two packets records, of which the program has read
    /// `read`.
    pub(crate) fn recorder_starts(&mut self, clock: PacketClock, read: u64) {
        self.recording = Some(Recording { clock, read, fetched: None, trust: Trust(TRUST) });
    }

    /// The recorder stops, or there is more than one
    pub(crate) fn recorder_stops(&mut self) {
        self.recording = None;
    }

    /// The program asked for the newest packet: it has fetched `packets` by
    /// now, all but the last one read. Ask for the time first.
    pub fn fetched(&mut self, packets: u64) {
        let at = self.seen;
        if let Some(recording) = &mut self.recording
            && packets > recording.fetched.map_or(recording.read, |(packets, _)| packets)
        {
            recording.trust.sign_of_life();
            recording.read = recording.read.max(packets - 1);
            recording.fetched = Some((packets, at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREQ: u64 = 10_000_000;
    const MS: u64 = FREQ / 1000;
    /// 10 ms at 48 kHz
    const PACKET: u64 = 480 * 8;

    fn running() -> PacketClock {
        let mut clock = PacketClock::new(FREQ, 48_000, 8, PACKET as u32).unwrap();
        clock.run(0);
        clock
    }

    /// Asks for the time every ms, as the timers do; returns the last answer
    fn ask(hold: &mut Hold, from: u64, to: u64) -> u64 {
        (from..=to).map(|ms| hold.time(ms * MS)).last().unwrap()
    }

    #[test]
    fn time_is_the_counter_while_everybody_is_in_time() {
        let mut hold = Hold::default();
        assert_eq!(hold.time(5), 5);
        hold.player_starts(running(), None);
        hold.recorder_starts(running(), 0);
        hold.wrote(PACKET, false);
        for n in 0..1000 {
            // Written and fetched late, but within the packet
            assert_eq!(ask(&mut hold, n * 10, n * 10 + 9), (n * 10 + 9) * MS);
            hold.wrote((n + 2) * PACKET, false);
            hold.fetched(n);
        }
        assert_eq!((hold.held(), hold.waits()), (0, false));
    }

    #[test]
    fn a_late_program_stops_the_time() {
        let mut hold = Hold::default();
        hold.player_starts(running(), None);
        hold.wrote(PACKET, false);
        // Packet 1 is missing: the time stays in packet 0
        assert_eq!(ask(&mut hold, 1, 25), 10 * MS - 1);
        assert!(hold.waits());
        hold.wrote(2 * PACKET, false);
        assert_eq!(hold.time(26 * MS), 11 * MS - 1);
        assert_eq!((hold.waits(), hold.held()), (false, 15 * MS + 1));
    }

    #[test]
    fn a_stall_of_any_length_costs_at_most_what_is_there() {
        let mut hold = Hold::default();
        hold.player_starts(running(), None);
        hold.wrote(PACKET, false);
        hold.time(3 * MS);
        hold.wrote(2 * PACKET, false);
        let night = 8 * 3600 * FREQ;
        assert_eq!(hold.time(night), 20 * MS - 1);
        // The program gets its time after the night
        assert_eq!(hold.time(night + 90 * MS), 20 * MS - 1);
        hold.wrote(3 * PACKET, false);
        assert_eq!(hold.time(night + 91 * MS), 21 * MS - 1);
    }

    #[test]
    fn a_program_that_hangs_stops_the_time_once() {
        let mut hold = Hold::default();
        hold.player_starts(running(), None);
        hold.wrote(PACKET, false);
        assert_eq!(ask(&mut hold, 1, 1000), 900 * MS - 1);
        let held = hold.held();
        assert!((100 * MS..=102 * MS).contains(&held), "{held}");
        // It comes back, but late every time: nobody waits for it now
        for ms in 1001..1500 {
            hold.time(ms * MS);
            if ms % 50 == 0 {
                hold.wrote(PACKET, false);
            }
        }
        assert_eq!(hold.held(), held);
        // Until it has been in time for a while
        (0..100).for_each(|_| hold.wrote(PACKET, false));
        hold.time(1500 * MS);
        assert!(hold.waits());
    }

    #[test]
    fn a_packet_is_not_written_over_before_it_was_read() {
        let mut hold = Hold::default();
        hold.recorder_starts(running(), 0);
        // Packet 2 goes where packet 0 is, which nobody has fetched
        assert_eq!(ask(&mut hold, 1, 25), 20 * MS - 1);
        hold.fetched(1);
        // It is being copied
        assert_eq!(hold.time(25 * MS + 1), 20 * MS - 1);
        assert!(hold.waits());
        assert_eq!(ask(&mut hold, 26, 27), 22 * MS - 2);
        // A stall while it copies packet 1
        hold.fetched(2);
        assert_eq!(hold.time(90 * MS), 30 * MS - 1);
        assert_eq!(hold.time(90 * MS + 10), 30 * MS - 1);
        assert_eq!(ask(&mut hold, 91, 92), 32 * MS - 11);
        // Asking for the same packet again changes nothing
        hold.fetched(2);
        assert_eq!(ask(&mut hold, 93, 120), 40 * MS - 1);
    }

    #[test]
    fn a_buffer_nobody_announces_is_never_overtaken() {
        let mut hold = Hold::default();
        hold.player_starts(running(), Some(0));
        let time = hold.time(3 * MS);
        hold.looked(time);
        assert_eq!(hold.time(80 * MS), 8 * MS);
        hold.looked(8 * MS);
        assert_eq!(hold.time(82 * MS), 10 * MS);
    }

    #[test]
    fn the_last_packet_is_followed_by_silence() {
        let mut hold = Hold::default();
        hold.player_starts(running(), None);
        hold.wrote(PACKET, true);
        assert_eq!(ask(&mut hold, 1, 50), 50 * MS);
        hold.player_stops();
        assert_eq!(hold.time(60 * MS), 60 * MS);
    }
}
