//! Shared folders (SMB). A connected one is a normal path, so listing, copying and opening files
//! need nothing special:
//!
//! - Linux: GVfs mounts it and its FUSE daemon gives the path. GVfs is an optional dependency, so
//!   [`support`] tells what is missing.
//! - Windows: the path is the UNC one (`\\nas\photos`).
//!
//! Everything blocks: the app calls it on a background executor. A password goes to the system
//! through a pipe, never through the arguments of a process, and is never logged.

use std::fmt;
use std::path::PathBuf;

pub use horreo_core::address::{AddressError, SmbAddress};

pub mod wsl;

#[cfg(unix)]
mod gvfs;
#[cfg(unix)]
use gvfs as system;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as system;

/// Whether this computer can open shared folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Ready,
    /// GVfs is not installed.
    MissingGvfs,
    /// GVfs is installed without its SMB part, which most distributions package apart.
    MissingSmb,
}

/// Who connects.
#[derive(Clone, PartialEq, Eq)]
pub enum Credentials {
    Guest,
    User {
        name: String,
        /// Empty for the one the server expects.
        domain: String,
        password: String,
        /// Whether the system keeps the password for the next time.
        save: bool,
    },
}

impl fmt::Debug for Credentials {
    /// Without the password, so it cannot reach a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Credentials::Guest => f.write_str("Guest"),
            Credentials::User { .. } => f.write_str("User(..)"),
        }
    }
}

/// Why a server did not open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    #[error("this computer cannot open shared folders")]
    Unsupported,
    /// The server wants a user, or did not accept this one.
    #[error("the server did not accept the user or the password")]
    Denied,
    /// The explanation of the system, in its language.
    #[error("{0}")]
    Failed(String),
}

/// A server or a share found in the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub address: SmbAddress,
}

/// Whether shared folders can be opened now. Cheap: it only looks for files.
pub fn support() -> Support {
    system::support()
}

/// The path of a share that is already connected.
pub fn connected_path(address: &SmbAddress) -> Option<PathBuf> {
    system::connected_path(address)
}

/// Connects a share and returns its path. Without `credentials` it uses the ones the system
/// already has.
pub fn connect(
    address: &SmbAddress,
    credentials: Option<&Credentials>,
) -> Result<PathBuf, ConnectError> {
    system::connect(address, credentials)
}

/// Whether the system can keep passwords.
pub fn can_save() -> bool {
    system::can_save()
}

/// The shares that are connected now. Empty on Windows, which connects by itself when needed.
pub fn connected() -> Vec<SmbAddress> {
    system::connected()
}

/// Disconnects a share.
pub fn disconnect(address: &SmbAddress) -> Result<(), ConnectError> {
    system::disconnect(address)
}

/// The shares of a server. Some servers only tell them to a known user.
pub fn shares(
    address: &SmbAddress,
    credentials: Option<&Credentials>,
) -> Result<Vec<Found>, ConnectError> {
    system::shares(address, credentials)
}

/// The servers that announce themselves in the local network. It takes seconds.
pub fn servers() -> Vec<Found> {
    system::servers()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_never_reaches_a_debug_text() {
        let credentials = Credentials::User {
            name: "ana".into(),
            domain: String::new(),
            password: "secret".into(),
            save: false,
        };
        assert_eq!(format!("{credentials:?}"), "User(..)");
    }
}
