//! Hórreo as the file manager of the desktop. Every change is the user's own (no administrator),
//! asked for in Settings, the command line or the Windows installer, and can be taken back:
//!
//! - [`shortcut`]: Win+E on Windows, Meta+E on KDE.
//! - [`folders`]: which application opens a folder.
//! - [`eject`]: removable disks.
//! - [`clipboard`]: the files copied here and in the other file managers.
//! - [`open`]: other applications, and which one opens each type of file.
//! - [`terminals`]: a terminal in a folder.
//! - [`fardo`]: extracting and compressing with Fardo.
//! - `portal`: choosing files for the other programs, on Linux.

pub mod clipboard;
pub mod eject;
#[cfg(target_os = "linux")]
mod entry;
pub mod fardo;
pub mod folders;
pub mod open;
#[cfg(target_os = "linux")]
pub mod portal;
pub mod shortcut;
pub mod terminals;

/// The desktop entry of Hórreo, which KDE and the MIME associations name.
pub const DESKTOP_FILE: &str = "codes.tanis.horreo.desktop";

/// Why the desktop could not be changed.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("this desktop does not support it")]
    Unsupported,
    #[error("{DESKTOP_FILE} is not installed")]
    NotInstalled,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[cfg(target_os = "linux")]
    #[error("the desktop did not answer: {0}")]
    Bus(#[from] zbus::Error),
    #[error("the desktop kept its own shortcut")]
    Ignored,
}

/// Whether one of the integrations is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// This system has no such thing.
    Unsupported,
}

/// Makes KDE read its catalogue of applications again. Other desktops do not have the tool.
#[cfg(target_os = "linux")]
fn refresh_catalogue() {
    use std::process::{Command, Stdio};
    let _ = Command::new("kbuildsycoca6")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Where the desktop entry is, when Hórreo is installed.
#[cfg(target_os = "linux")]
pub fn installed_entry() -> Option<std::path::PathBuf> {
    entry::data_folders()
        .into_iter()
        .map(|folder| folder.join("applications").join(DESKTOP_FILE))
        .find(|path| path.exists())
}
