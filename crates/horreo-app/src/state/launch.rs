//! What the command line asks to open: folders, files, shared folders and the addresses another
//! application passes (`file://`, `trash:/`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use horreo_core::{Scheme, ServerAddress};

use super::place::Place;

/// Something to open in a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Place(Place),
    /// A file or folder to select inside its folder.
    Show(PathBuf),
    /// A shared folder, which must be connected first.
    Share(ServerAddress),
}

#[cfg(windows)]
impl Target {
    pub fn folder(&self) -> Option<PathBuf> {
        match self {
            Target::Place(place) => place.folder().map(Path::to_path_buf),
            Target::Show(_) | Target::Share(_) => None,
        }
    }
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
    if text.contains("://")
        && let Ok(address) = ServerAddress::parse(&text)
        && (address.scheme == Scheme::Smb || horreo_net::SSH)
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

/// What Windows opens for another application: the path of a folder, or a place of its own such as
/// `::{GUID}`, returned as the error when Hórreo has nothing like it.
#[cfg(windows)]
pub fn from_windows(arguments: &[OsString]) -> Result<Target, String> {
    const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
    const RECYCLE_BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
    let home = || Target::Place(Place::Folder(dirs::home_dir().unwrap_or_default()));
    let Some(argument) = arguments.first() else {
        return Ok(home());
    };
    if Path::new(argument).is_absolute() {
        return Ok(target(argument, Path::new("")));
    }
    let text = argument.to_string_lossy();
    // The dot of the command in the registry.
    match text.strip_suffix(r"\.").unwrap_or(&text) {
        place if place.eq_ignore_ascii_case(THIS_PC) => Ok(home()),
        place if place.eq_ignore_ascii_case(RECYCLE_BIN) => Ok(Target::Place(Place::Trash)),
        place => Err(place.to_string()),
    }
}

/// `file:///home/ana/My%20files`. The host of the address, if any, is this computer.
fn from_file_url(url: &str) -> PathBuf {
    let path = url.find('/').map_or("/", |slash| &url[slash..]);
    // An address and a file URL escape the same way: reuse it for each part.
    let decoded: Vec<String> = path
        .split('/')
        .map(|part| {
            ServerAddress::parse(&format!("smb://x/{part}"))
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
        assert!(matches!(
            one("sftp://ana@nas/srv"),
            Target::Place(Place::Server(_))
        ));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn windows_opens_folders_disks_and_its_own_places() {
        let open = |text: &str| from_windows(&[text.into()]);
        let folder = |path: &str| Ok(Target::Place(Place::Folder(path.into())));
        assert_eq!(open(r"C:\Users\Ana\."), folder(r"C:\Users\Ana"));
        assert_eq!(open(r"C:\\."), folder(r"C:\"));
        assert_eq!(open(r"\\nas\photos\."), folder(r"\\nas\photos"));
        assert_eq!(
            open(r"::{645FF040-5081-101B-9F08-00AA002F954E}\."),
            Ok(Target::Place(Place::Trash))
        );
        let panel = "::{26EE0668-A00A-44D7-9371-BEB064C98683}";
        assert_eq!(open(&format!(r"{panel}\.")), Err(panel.to_string()));
    }
}
