//! What the core and the crates below it need from Windows and do not call
//! themselves. The program hands its [`Os`] in once at start ([`install`]);
//! the core calls it through [`os`], and the crates below get their hooks
//! filled in from it. A crate of the codecs, processing, profiles or stack
//! layer that needs something from the OS gets a hook here, and the core a
//! call in os-api, not a dependency on win-sys (docs/architecture.md, Crate
//! Structure).
//!
//! Nothing here is called for a packet or an audio block: a thread raises
//! its priority once as it starts.
//!
//! The threads' priority hooks are set in `Service::new`, with the
//! service's other start-up steps ([`install_thread_priorities`]).

use std::sync::{Arc, OnceLock};

use os_api::Os;

/// Log target: where the priority hooks were before (verbose logging and
/// the reports match on the module's path)
const LOG_TARGET: &str = "bluecaster_core::service";

static OS: OnceLock<Arc<dyn Os>> = OnceLock::new();

/// Hands `os` to the core and fills the hooks in, once per process: the
/// first one stays. Every program that uses the core calls it first, before
/// a stream, a stack or a file of the settings folder.
pub fn install(os: Arc<dyn Os>) {
    OS.get_or_init(|| {
        let (at, us) = os.steady_moment();
        pipeline::clicks::set_shared_clock(at, us);
        // The pairing keys encrypted at rest
        bt_store::secret_files::set(bt_store::secret_files::SecretFiles {
            read: |path| self::os().read_secret(path),
            write: |path, data| self::os().write_secret(path, data),
        });
        // A crash report that names the failed BTstack check
        bt_host::set_check_failed_hook(|reason| self::os().before_fatal_end(reason));
        os
    });
}

/// What the program handed in. Panics when it did not call [`install`]: a
/// mistake in the program, never a user's setup.
pub(crate) fn os() -> &'static dyn Os {
    // This crate's unit tests run on the stand-in
    #[cfg(test)]
    install(Arc::new(os_api::fake::FakeOs::default()));
    &**OS.get().expect("the program did not call bluecaster_core::os_hooks::install at start")
}

/// For a test run by hand (ignored) that reads this PC: the real Windows.
/// Run it alone, as the first one installed stays.
#[cfg(test)]
pub(crate) fn install_this_pc() {
    install(Arc::new(os_host::HostOs {}));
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
    let guard = match os().raise_to_pro_audio() {
        Ok(p) => {
            tracing::info!(target: LOG_TARGET, "{thread}: MMCSS Pro Audio (task {})", p.task);
            Some(p.guard)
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
    use super::*;
    use os_api::Secrets as _;

    /// bt-store's files are the program's secret files
    #[test]
    fn the_pairing_files_use_what_was_handed_in() {
        os();
        let dir = std::env::temp_dir().join(format!("bluecaster-os-hooks-{}", std::process::id()));
        let file = crate::paths::link_keys_file(&dir);
        bt_store::link_keys::store(&file, &[1, 2, 3, 4, 5, 6], &[7; 16], 4);
        assert!(os_api::secrets::is_encrypted(&std::fs::read(&file).unwrap()));
        assert!(os_api::fake::FakeOs::default().read_secret(&file).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
