//! What the core takes from the operating system (os-api's roles),
//! implemented for each system BlueCaster runs on. The program makes one
//! [`HostOs`] at start and hands it to the core; nothing else names this
//! crate.
//!
//! - `windows`: `WindowsOs`, on win-sys. win-sys stays a thin crate of safe
//!   calls that knows no trait, and this crate only passes calls on: the
//!   arguments, the results and the errors as os-api has them.
//! - `macos`: `MacOs`, on std and the tools macOS comes with. What needs a
//!   system framework is not there yet, and says so.
//! - `macos_text`: reads what those tools print. Its tests run on every
//!   system.
//! - `linux`: `LinuxOs`, on std and the files in /proc. What is not there yet
//!   says so, too.
//! - `linux_text`: reads those files and the language variables. Its tests
//!   run on every system.
//! - `unix`: what is the same on every system but Windows, for `MacOs`,
//!   `LinuxOs` and the types of further systems to call.
//!
//! A system without a type here has no [`HostOs`]: the crate builds, but the
//! program does not.
//!
//! Never add here: a decision (that is the core's), a log line, a system
//! call of its own (win-sys'), or unsafe code.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod linux_text;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", test))]
mod macos_text;
// Only macOS calls all of it. Linux asks no tools and writes its secrets
// itself, a system without a type of its own calls none of it yet, and on
// Windows only the tests build it.
#[cfg(any(not(windows), test))]
#[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "not all of it is called on this system"))]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::LinuxOs;
#[cfg(target_os = "macos")]
pub use macos::MacOs;
#[cfg(windows)]
pub use windows::WindowsOs;

/// The operating system this program was built for. Its value is
/// `HostOs {}`, on every system.
#[cfg(windows)]
pub type HostOs = WindowsOs;
/// The operating system this program was built for. Its value is
/// `HostOs {}`, on every system.
#[cfg(target_os = "macos")]
pub type HostOs = MacOs;
/// The operating system this program was built for. Its value is
/// `HostOs {}`, on every system.
#[cfg(target_os = "linux")]
pub type HostOs = LinuxOs;
