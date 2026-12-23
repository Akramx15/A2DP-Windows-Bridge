//! What is the same on every system but Windows: the answers about things
//! only Windows has, the clock, the secrets while no key store is used, and
//! how a system's own tools are asked. Free functions, which each system's
//! type calls. Std only; the tests run on Windows too.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use os_api::OsError;
use os_api::power::{PlanUsb, SleepSetup};
use os_api::secrets::is_encrypted;
use os_api::system::{Hive, RegValue, SecurityProduct, WindowsVersion};

// ---- What is not there yet -----------------------------------------------

/// The code of a call that is not there yet: os-api's codes are HRESULTs,
/// and this is E_NOTIMPL
pub(crate) const NOT_IMPLEMENTED: u32 = 0x8000_4001;

pub(crate) fn not_yet(what: &str) -> OsError {
    OsError { code: NOT_IMPLEMENTED, text: format!("{what}: not implemented on {} yet", std::env::consts::OS) }
}

fn unsupported(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, format!("{what} on {} yet", std::env::consts::OS))
}

// ---- The system's own tools ----------------------------------------------

/// What a tool of the system prints; None if it does not run or reports an
/// error. Give its full path, so that nothing in PATH takes its place.
pub(crate) fn ask(tool: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(tool).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The first line of a tool's answer without the space around it; None if
/// that leaves nothing
pub(crate) fn one_line(text: &str) -> Option<String> {
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

// ---- The clock -----------------------------------------------------------

/// os-api's `steady_moment`. `Instant` is the right clock already: std reads
/// CLOCK_UPTIME_RAW on macOS and CLOCK_MONOTONIC on Linux, which every
/// process shares and nobody can set. Std gives out no number for it except
/// in its `Debug` text, so that is read, until a crate with unsafe code can
/// ask the clock itself.
///
/// Should a later Rust word it differently, the date's clock stands in.
/// Every process of one build then does the same, but their times drift
/// apart when that clock is set, or the computer sleeps, between their
/// starts. This module's test fails in that case.
pub(crate) fn steady_moment() -> (Instant, u64) {
    let now = Instant::now();
    let us = instant_us(&format!("{now:?}")).unwrap_or_else(|| {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros().try_into().unwrap_or(0))
    });
    (now, us)
}

/// The clock reading in microseconds of an `Instant` as its `Debug` prints
/// it on macOS and Linux
/// (`Instant { tv_sec: 5, tv_nsec: 250000000 }`)
fn instant_us(debug: &str) -> Option<u64> {
    let field = |name: &str| -> Option<u64> {
        let rest = debug.split_once(name)?.1;
        rest[..rest.find([',', ' ', '}'])?].parse().ok()
    };
    field("tv_sec: ")?.checked_mul(1_000_000)?.checked_add(field("tv_nsec: ")? / 1_000)
}

// ---- Secrets while no key store is used ----------------------------------

/// Refused: std has no encryption, and neither a plain-text file nor a
/// scrambled one may pass as a protected one. Pairings then last until the
/// program ends.
pub(crate) fn write_secret(_path: &Path, _data: &[u8]) -> io::Result<()> {
    Err(unsupported("secrets cannot be encrypted, so they are not saved"))
}

/// A plain-text file is returned and stays as it is, as on Windows when it
/// cannot be encrypted. An encrypted one stays in place too, with an error
/// that is not NotFound: nothing is written over it, and it is not damaged,
/// only not readable here.
pub(crate) fn read_secret(path: &Path) -> io::Result<Vec<u8>> {
    let bytes = std::fs::read(path)?;
    if is_encrypted(&bytes) {
        return unprotect(&bytes);
    }
    Ok(bytes)
}

pub(crate) fn unprotect(_blob: &[u8]) -> io::Result<Vec<u8>> {
    Err(unsupported("encrypted files cannot be read"))
}

// ---- What only Windows has -----------------------------------------------

/// Only Windows has Ctrl+Alt+Del as a protected key
pub(crate) fn software_sas_policy() -> Option<u32> {
    None
}

pub(crate) fn send_sas_as_service() -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "only Windows has Ctrl+Alt+Del as a protected key"))
}

/// Power plans
pub(crate) fn plan_usb() -> PlanUsb {
    PlanUsb::default()
}

/// Fast startup and Modern Standby
pub(crate) fn sleep_setup() -> SleepSetup {
    SleepSetup::default()
}

/// A timer resolution that programs change for each other
pub(crate) fn timer_resolution() -> Option<Duration> {
    None
}

/// The session Windows keeps for services
pub(crate) fn in_service_session() -> bool {
    false
}

/// This is not Windows: every field stays empty
pub(crate) fn windows_version() -> WindowsVersion {
    WindowsVersion::default()
}

pub(crate) fn reg_key_exists(_hive: Hive, _key: &str) -> bool {
    false
}

pub(crate) fn reg_string(_hive: Hive, _key: &str, _name: &str) -> RegValue<()> {
    RegValue::Missing
}

/// Windows Security's list
pub(crate) fn security_products() -> Result<Vec<SecurityProduct>, String> {
    Err("only Windows keeps a list of them".to_owned())
}

/// A setting of Microsoft Defender
pub(crate) fn controlled_folder_access() -> RegValue<u32> {
    RegValue::Missing
}

/// A setting of Windows
pub(crate) fn memory_integrity() -> RegValue<u32> {
    RegValue::Missing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tools_one_line_answer() {
        assert_eq!(one_line("My Mac\n").as_deref(), Some("My Mac"));
        assert_eq!(one_line("\n"), None);
        assert_eq!(one_line(""), None);
    }

    #[test]
    fn the_reading_of_a_clock() {
        assert_eq!(instant_us("Instant { tv_sec: 5, tv_nsec: 250000999 }"), Some(5_250_000));
        // Another system's, or a later Rust's
        assert_eq!(instant_us("Instant { t: 12.5s }"), None);
    }

    /// The number comes from the clock every process shares, not from the
    /// stand-in
    #[cfg(not(windows))]
    #[test]
    fn the_moment_is_read_from_the_steady_clock() {
        let (at, us) = steady_moment();
        assert_eq!(instant_us(&format!("{at:?}")), Some(us));
    }

    #[test]
    fn no_secret_is_written_unprotected() {
        let dir = std::env::temp_dir().join(format!("bluecaster-unix-secrets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("keys");
        assert_eq!(write_secret(&file, b"key").unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(read_secret(&file).unwrap_err().kind(), io::ErrorKind::NotFound);
        // A file that is there stays as it is
        std::fs::write(&file, b"plain").unwrap();
        assert_eq!(read_secret(&file).unwrap(), b"plain");
        let encrypted = [os_api::secrets::MAGIC.as_slice(), b"blob"].concat();
        std::fs::write(&file, &encrypted).unwrap();
        assert_eq!(read_secret(&file).unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(std::fs::read(&file).unwrap(), encrypted);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
