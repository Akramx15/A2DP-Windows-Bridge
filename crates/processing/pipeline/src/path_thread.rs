//! The threads that build or run an audio path: all of them get their stack
//! from here, none the default of its process or of Rust.
//!
//! The main thread of a Windows program has the 1 MiB that the linker gives
//! it, and a spawned thread has Rust's default. Code that starts a path moves
//! between them: the broadcast's rear on a second adapter ran on the main
//! thread of its own process, and overflowed it. So no path is built on a main
//! thread, and the size is stated once.

use std::thread::Builder;

/// The stack of a thread that builds or runs an audio path.
///
/// Measured on Windows, unoptimised, where frames are at their largest: the
/// start of a path takes 80 KiB at most, the process for a second adapter
/// needs less than 96 KiB for all it does, and a whole session (connection,
/// negotiation and stream) less than 192 KiB. This is ten times that. Only
/// the pages that are used take memory, so a smaller stack would save nothing.
pub const STACK_SIZE: usize = 2 * 1024 * 1024;

/// A new thread for an audio path, to be spawned
pub fn builder(name: &str) -> Builder {
    Builder::new().name(name.into()).stack_size(STACK_SIZE)
}

/// Runs `f` on such a thread and waits for it: for a program's main thread,
/// whose own stack is not ours to choose. A panic in `f` goes on in the
/// caller.
pub fn run<T: Send>(name: &str, f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let thread = builder(name).spawn_scoped(s, f).expect("spawning a thread for the audio path");
        thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_gives_back_what_the_thread_made() {
        let words = ["a", "b"];
        let (name, n) = run("path", || (std::thread::current().name().map(String::from), words.len()));
        assert_eq!((name.as_deref(), n), (Some("path"), 2));
    }

    #[test]
    fn a_panic_reaches_the_caller() {
        let caught = std::panic::catch_unwind(|| run("path", || panic!("in the thread")));
        assert_eq!(caught.unwrap_err().downcast_ref::<&str>(), Some(&"in the thread"));
    }
}
