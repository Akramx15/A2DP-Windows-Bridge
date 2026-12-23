//! [`HighTimerResolution`] on systems other than Windows: nothing to raise.
//! Their timers have no 15.6 ms tick (timer_resolution.rs), so the run loop's
//! waits are fine enough as they are. Same API, so callers need no `cfg`.

/// Changes nothing on this system
#[derive(Debug, Default)]
pub struct HighTimerResolution {}

impl HighTimerResolution {
    pub fn new() -> HighTimerResolution {
        HighTimerResolution {}
    }
}
