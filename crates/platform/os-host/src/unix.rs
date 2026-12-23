//! What is the same on every system but Windows: the answers about things
//! only Windows has, the clock, the secrets while no key store is used, and
//! how a system's own tools are asked. Free functions, which each system's
//! type calls. Std only; the tests run on Windows too, except those of the
//! secrets, whose files need POSIX permissions.

use std::io;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use os_api::OsError;
use os_api::power::{PlanUsb, SleepSetup};
use os_api::system::{Hive, RegValue, SecurityProduct, WindowsVersion};

// ---- What is not there yet -----------------------------------------------

/// The code of a call that is not there yet: os-api's codes are HRESULTs,
/// and this is E_NOTIMPL
pub(crate) const NOT_IMPLEMENTED: u32 = 0x8000_4001;

pub(crate) fn not_yet(what: &str) -> OsError {
    OsError { code: NOT_IMPLEMENTED, text: format!("{what}: not implemented on {} yet", std::env::consts::OS) }
}

/// IMAGE_FILE_MACHINE_*, as os-api names a processor architecture
pub(crate) const MACHINE_X64: u16 = 0x8664;
pub(crate) const MACHINE_ARM64: u16 = 0xAA64;

// ---- The system's own tools ----------------------------------------------

/// What a tool of the system prints; None if it does not run or reports an
/// error. Give its full path, so that nothing in PATH takes its place.
#[cfg_attr(target_os = "linux", expect(dead_code, reason = "Linux answers from files"))]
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

/// Plain files that only this user can read. Nothing encrypts them yet, so
/// their permissions are all that keeps other users out.
#[cfg(not(windows))]
pub(crate) mod secrets {
    use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
    use std::io::{self, Write as _};
    use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
    use std::path::{Path, PathBuf};

    use os_api::secrets::is_encrypted;

    /// A secret file and its folder: for this user alone
    const SECRET_FILE: u32 = 0o600;
    const SECRET_FOLDER: u32 = 0o700;

    /// An encrypted file is one of Windows'. It stays in place, with an error
    /// that is not NotFound: nothing is written over it, and it is not
    /// damaged, only not readable here.
    pub(crate) fn read_secret(path: &Path) -> io::Result<Vec<u8>> {
        let data = fs::read(path)?;
        if is_encrypted(&data) {
            return unprotect(&data);
        }
        // The keys are of use even where the permissions cannot be changed
        let _ = keep_private(path);
        Ok(data)
    }

    /// A folder that is there already keeps its permissions: it may hold
    /// more than BlueCaster's files
    pub(crate) fn write_secret(path: &Path, data: &[u8]) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            DirBuilder::new().recursive(true).mode(SECRET_FOLDER).create(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        // One left behind by a crash
        match fs::remove_file(&tmp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        write_private(&tmp, data).and_then(|()| fs::rename(&tmp, path)).inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
    }

    pub(crate) fn unprotect(_blob: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("encrypted files cannot be read on {} yet", std::env::consts::OS),
        ))
    }

    /// Takes the other users' access to a secret file away, which a file
    /// copied here from elsewhere may give
    fn keep_private(path: &Path) -> io::Result<()> {
        let file = File::open(path)?;
        if file.metadata()?.permissions().mode() & 0o077 != 0 {
            file.set_permissions(Permissions::from_mode(SECRET_FILE))?;
        }
        Ok(())
    }

    /// Writes a new file that no other user can open at any moment
    fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).mode(SECRET_FILE).open(path)?;
        file.write_all(data)?;
        file.sync_all()
    }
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
}

#[cfg(all(test, not(windows)))]
mod secret_tests {
    use std::fs::{self, Permissions};
    use std::io;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};

    use super::secrets::{read_secret, write_secret};

    /// A folder of the test's own, not made yet
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bluecaster-unix-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// A file every user can read, in a folder every user can open
    fn wide_file(root: &Path, data: &[u8]) -> PathBuf {
        fs::create_dir_all(root).unwrap();
        fs::set_permissions(root, Permissions::from_mode(0o755)).unwrap();
        let file = root.join("keys");
        fs::write(&file, data).unwrap();
        fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
        file
    }

    #[test]
    fn a_secret_is_this_users_alone() {
        let root = folder("secrets");
        let file = root.join("pairing").join("keys");
        assert_eq!(read_secret(&file).unwrap_err().kind(), io::ErrorKind::NotFound);
        write_secret(&file, b"first").unwrap();
        assert_eq!(read_secret(&file).unwrap(), b"first");
        assert_eq!((mode(&file), mode(&root.join("pairing")), mode(&root)), (0o600, 0o700, 0o700));
        // Over the old file, with one a crash left behind
        let left = root.join("pairing").join("keys.tmp");
        fs::write(&left, b"half").unwrap();
        write_secret(&file, b"second").unwrap();
        assert_eq!(read_secret(&file).unwrap(), b"second");
        assert_eq!(mode(&file), 0o600);
        assert!(!left.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copied_secret_becomes_private() {
        let root = folder("copied");
        let file = wide_file(&root, b"key");
        assert_eq!(read_secret(&file).unwrap(), b"key");
        assert_eq!(mode(&file), 0o600);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn writing_over_a_wide_file_makes_it_private() {
        let root = folder("wide");
        let file = wide_file(&root, b"old");
        write_secret(&file, b"new").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(mode(&file), 0o600);
        // The folder was there before and stays as it is
        assert_eq!(mode(&root), 0o755);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_write_leaves_no_file_behind() {
        let root = folder("failed");
        // A folder in the file's place, which no file can replace
        let file = root.join("keys");
        fs::create_dir_all(&file).unwrap();
        assert!(write_secret(&file, b"key").is_err());
        assert!(file.is_dir());
        assert!(!root.join("keys.tmp").exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// Windows' files cannot be read here, and are left as they are
    #[test]
    fn an_encrypted_secret_stays() {
        let root = folder("encrypted");
        let encrypted = [os_api::secrets::MAGIC.as_slice(), b"blob"].concat();
        let file = wide_file(&root, &encrypted);
        assert_eq!(read_secret(&file).unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(fs::read(&file).unwrap(), encrypted);
        let _ = fs::remove_dir_all(&root);
    }
}
