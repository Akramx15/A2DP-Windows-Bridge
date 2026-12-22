//! What the crates below the core need from Windows and do not call
//! themselves: they take it through a hook, and this module fills the hooks
//! in from win-sys. A crate of the codecs, processing, profiles or stack
//! layer that needs something from the OS gets a hook here, not a dependency
//! on win-sys (docs/architecture.md, Crate Structure).
//!
//! The threads' priority hooks are set in `Service::new`, with the
//! service's other start-up steps ([`install_thread_priorities`]).

/// Log target: where the priority hooks were before (verbose logging and
/// the reports match on the module's path)
const LOG_TARGET: &str = "bluecaster_core::service";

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

/// The threads that every media packet passes through raise their own
/// priority as they start: the encode threads, the USB writer, BTstack's
/// run loop
pub(crate) fn install_thread_priorities() {
    pipeline::set_thread_priority_hook(|| pro_audio("encode thread"));
    hci_transport::set_thread_priority_hook(pro_audio);
    bt_host::set_runloop_priority_hook(|| pro_audio("BTstack thread"));
}

/// MMCSS "Pro Audio" for the calling thread (the priority hooks). Said in
/// the log either way: a thread that runs without it is one place a
/// stutter can come from (issue #84).
fn pro_audio(thread: &str) -> Box<dyn std::any::Any> {
    let guard = match win_sys::mmcss::MmcssGuard::register(win_sys::mmcss::MmcssTask::ProAudio) {
        Ok(g) => {
            tracing::info!(target: LOG_TARGET, "{thread}: MMCSS Pro Audio (task {})", g.task_index());
            Some(g)
        }
        Err(e) => {
            tracing::warn!(target: LOG_TARGET, "{thread}: MMCSS registration failed, normal priority: {e}");
            None
        }
    };
    Box::new(guard)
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
