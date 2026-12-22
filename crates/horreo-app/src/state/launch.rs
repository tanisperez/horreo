//! What the command line asks to open: folders, files, shared folders and the addresses another
//! application passes (`file://`, `trash:/`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use horreo_core::SmbAddress;

use super::place::Place;

/// Something to open in a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Place(Place),
    /// A file or folder to select inside its folder.
    Show(PathBuf),
    /// A shared folder, which must be connected first.
    Share(SmbAddress),
}

/// Reads each argument, with relative paths from `current`. What does not exist is still a folder:
/// its tab says so.
pub fn targets(arguments: &[OsString], current: &Path) -> Vec<Target> {
    arguments
        .iter()
        .map(|argument| target(argument, current))
        .collect()
}

fn target(argument: &OsString, current: &Path) -> Target {
    let text = argument.to_string_lossy();
    if text.starts_with("trash:") {
        return Target::Place(Place::Trash);
    }
    if text.to_lowercase().starts_with("smb://")
        && let Ok(address) = SmbAddress::parse(&text)
    {
        return match address.share {
            Some(_) => Target::Share(address),
            None => Target::Place(Place::Server(address)),
        };
    }
    let path = match text.strip_prefix("file://") {
        Some(url) => from_file_url(url),
        None => current.join(argument),
    };
    let path = without_dots(&path);
    match path.is_file() {
        true => Target::Show(path),
        false => Target::Place(Place::Folder(path)),
    }
}

/// `file:///home/ana/My%20files`. The host of the address, if any, is this computer.
fn from_file_url(url: &str) -> PathBuf {
    let path = url.find('/').map_or("/", |slash| &url[slash..]);
    // An address and a file URL escape the same way: reuse it for each part.
    let decoded: Vec<String> = path
        .split('/')
        .map(|part| {
            SmbAddress::parse(&format!("smb://x/{part}"))
                .ok()
                .and_then(|address| address.share)
                .unwrap_or_default()
        })
        .collect();
    let decoded = decoded.join("/");
    #[cfg(windows)]
    let decoded = decoded.trim_start_matches('/').replace('/', "\\");
    PathBuf::from(decoded)
}

/// Takes out `.` and `..` without following links, so `horreo .` has a name to show.
fn without_dots(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            part => clean.push(part),
        }
    }
    clean
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn one(argument: &str) -> Target {
        target(&argument.into(), Path::new("/home/ana"))
    }

    fn folder(path: &str) -> Target {
        Target::Place(Place::Folder(path.into()))
    }

    #[test]
    fn folders_relative_absolute_and_as_an_address() {
        assert_eq!(one("."), folder("/home/ana"));
        assert_eq!(one("../eva/./Docs"), folder("/home/eva/Docs"));
        assert_eq!(one("file:///srv/My%20files"), folder("/srv/My files"));
        assert_eq!(one("file://localhost/srv"), folder("/srv"));
        assert_eq!(one("trash:/"), Target::Place(Place::Trash));
    }

    #[test]
    fn a_file_is_shown_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "").unwrap();
        assert_eq!(one(file.to_str().unwrap()), Target::Show(file));
    }

    #[test]
    fn a_share_connects_and_a_server_lists() {
        assert!(matches!(one("smb://nas/photos"), Target::Share(_)));
        assert!(matches!(one("SMB://nas"), Target::Place(Place::Server(_))));
    }
}
