//! BlueCaster prototype (see SOURCE.txt): transfer completions on a thread
//! pool of nusb's own instead of the process's default pool, so a
//! measurement can raise those threads' priority without touching the
//! default pool's other work. Not used unless [`use_private`] is called
//! before a device is opened.

use std::sync::OnceLock;

/// The pool's size and what each of its threads runs once, first
#[derive(Clone, Copy)]
pub(crate) struct PoolConfig {
    pub(crate) threads: u32,
    pub(crate) on_thread: fn(),
}

static CONFIG: OnceLock<PoolConfig> = OnceLock::new();

/// Completions of devices opened from now on run on a private pool of
/// `threads` threads (at least 1); each thread runs `on_thread` once
/// before its first completion. Only the first call counts.
pub fn use_private(threads: u32, on_thread: fn()) {
    let _ = CONFIG.set(PoolConfig {
        threads: threads.max(1),
        on_thread,
    });
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn config() -> Option<PoolConfig> {
    CONFIG.get().copied()
}
