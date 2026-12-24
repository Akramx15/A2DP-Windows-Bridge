//! What the core takes from the system (os-api), handed in from os-host

use std::sync::Arc;

/// The first step of every mode of this program (and of its tests that use
/// the core), before anything uses the core or the crates below it
pub(crate) fn install() {
    bluecaster_core::os_hooks::install(Arc::new(os_host::HostOs {}));
}

#[cfg(all(test, windows))]
mod tests {
    /// Both cores of classic surround compare these times
    #[test]
    fn the_clicks_run_on_the_clock_every_process_shares() {
        super::install();
        for _ in 0..100 {
            let before = win_sys::perf::steady_us();
            let now = pipeline::clicks::now_us();
            let after = win_sys::perf::steady_us();
            // The two reads the clocks were tied by are a moment apart
            assert!(before <= now + 50 && now <= after + 50, "{before} {now} {after}");
        }
    }
}
