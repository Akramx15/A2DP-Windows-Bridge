//! How the files that hold keys are read and written: encrypted for the
//! account the program runs as. Encryption is the operating system's, so the
//! platform layer does it, and the program sets it once at start ([`set`];
//! `bluecaster_core::os_hooks` for BlueCaster).
//!
//! Without it every read and write fails. Keys are never written as plain
//! text because a program forgot to set it. On a system without a
//! keystore for the encryption's key (some Linux systems, and macOS until
//! BlueCaster uses the Keychain), the platform layer saves them as plain
//! files only the user can read.

use std::io;
use std::path::Path;
use std::sync::OnceLock;

/// The platform layer's two calls
#[derive(Clone, Copy)]
pub struct SecretFiles {
    /// The file's content, decrypted. NotFound when there is no file, or
    /// when this account cannot decrypt it.
    pub read: fn(&Path) -> io::Result<Vec<u8>>,
    /// Writes the data encrypted: the folder is made, and the old file stays
    /// until the new one is complete
    pub write: fn(&Path, &[u8]) -> io::Result<()>,
}

static SECRET_FILES: OnceLock<SecretFiles> = OnceLock::new();

/// Sets how this process reads and writes the files; the first one set stays
pub fn set(files: SecretFiles) {
    let _ = SECRET_FILES.set(files);
}

fn get() -> io::Result<SecretFiles> {
    // This crate's unit tests run on the real encryption
    #[cfg(test)]
    set(SecretFiles { read: win_sys::dpapi::read_secret, write: win_sys::dpapi::write_secret });
    SECRET_FILES.get().copied().ok_or_else(|| {
        // A mistake in the program, never a user's setup
        tracing::error!("pairing files: not read or written, their encryption was not set at start");
        io::Error::new(io::ErrorKind::Unsupported, "the program did not set how secret files are encrypted")
    })
}

pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    (get()?.read)(path)
}

pub(crate) fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    (get()?.write)(path, data)
}
