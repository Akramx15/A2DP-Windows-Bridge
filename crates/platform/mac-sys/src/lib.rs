//! The macOS system calls BlueCaster needs and no safe Rust library covers,
//! as small safe functions. Like win-sys on Windows, this is the one crate
//! with unsafe code for macOS: it takes no decision and writes no log line.
//!
//! - [`thread_priority`]: the scheduling of the threads that carry audio.
//!
//! Empty on other systems.

#![cfg(target_os = "macos")]

pub mod thread_priority;
