//! What the crates below the core need from Windows and do not call
//! themselves: they take it through a hook, and this module fills the hooks
//! in from win-sys. A crate of the codecs, processing, profiles or stack
//! layer that needs something from the OS gets a hook here, not a dependency
//! on win-sys (docs/architecture.md, Crate Structure).
//!
//! The threads' priority hooks are set in `Service::new`, with the
//! service's other start-up steps.

/// Fills the hooks in, once per process however often it is called. Every
/// program that uses the core calls it first, before a stream, a stack or a
/// file of the settings folder.
pub fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let (at, us) = win_sys::perf::steady_moment();
        pipeline::clicks::set_shared_clock(at, us);
        // The pairing keys encrypted at rest
        bt_store::secret_files::set(bt_store::secret_files::SecretFiles {
            read: win_sys::dpapi::read_secret,
            write: win_sys::dpapi::write_secret,
        });
        // A crash report that names the failed BTstack check
        bt_host::set_check_failed_hook(win_sys::crash::before_fatal_end);
    });
}

#[cfg(test)]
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
