//! Files only this account can read: the pairing keys at rest

use std::io;
use std::path::Path;

/// Encrypts for the account the process runs as, in the process's [`Scope`].
/// On a system without encryption for secrets yet (macOS and Linux today),
/// they are saved as plain files only the user can read.
pub trait Secrets: Send + Sync {
    /// The content of the secret file `path`. A plain-text file is returned
    /// as it is and rewritten encrypted. NotFound when there is no file, or
    /// when this account cannot decrypt it (it is then set aside).
    fn read_secret(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Writes `data` encrypted to `path`: the folder is made, and the old
    /// file stays until the new one is complete
    fn write_secret(&self, path: &Path, data: &[u8]) -> io::Result<()>;
    /// The data of an encrypted file's content after [`MAGIC`]; an error
    /// when another account (or PC, or scope) encrypted it, or it is damaged
    fn unprotect(&self, blob: &[u8]) -> io::Result<Vec<u8>>;
    /// This process keeps its secrets in the service's scope from now on
    /// (the core in service mode, at start, before any secret is read)
    fn use_service_scope(&self);
    /// The scope this process uses
    fn secret_scope(&self) -> Scope;
}

/// Start of an encrypted file (none of the plain-text formats starts so)
pub const MAGIC: &[u8; 8] = b"BCDPAPI1";

/// Whose files the secrets are: the one place that decides how they are
/// protected. Both scopes encrypt for the account the process runs as
/// (DPAPI's user scope) and never with CRYPTPROTECT_LOCAL_MACHINE, which
/// lets any process on the PC decrypt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The signed-in user's folder (the app, the session agent)
    User,
    /// The service's data folder (the core in service mode, for the
    /// service's own account)
    Service,
}

/// Whether the file's bytes are an encrypted file
pub fn is_encrypted(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}
