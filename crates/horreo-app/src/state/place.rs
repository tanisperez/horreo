//! What a tab can show.

use std::path::{Path, PathBuf};

use horreo_core::crumbs::name_of;
use horreo_core::{Scheme, ServerAddress};
use rust_i18n::t;

/// A place a tab can go to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Place {
    /// A folder of a disk, or of a connected share.
    Folder(PathBuf),
    /// The shares of a server. A computer over SSH has none: it connects and gives way to its
    /// folder.
    Server(ServerAddress),
    Trash,
}

impl Place {
    /// The folder of the disk, when it is one.
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Place::Folder(path) => Some(path),
            Place::Server(_) | Place::Trash => None,
        }
    }

    /// The name of the tab and the window.
    pub fn name(&self) -> String {
        match self {
            Place::Folder(path) if dirs::home_dir().as_deref() == Some(path) => {
                t!("place.home").into_owned()
            }
            Place::Folder(path) => share_name(path)
                .or_else(|| wsl_name(path))
                .unwrap_or_else(|| name_of(path)),
            Place::Server(address) => address.server(),
            Place::Trash => t!("place.trash").into_owned(),
        }
    }
}

/// The computer over SSH whose root GVfs shows in this folder, `sftp:host=nas,user=ana`.
pub fn mounted_computer(path: &Path) -> Option<ServerAddress> {
    ServerAddress::from_gvfs(path.file_name()?.to_str()?)
        .filter(|address| address.scheme == Scheme::Sftp)
}

/// `photos` for the folder where GVfs mounts it, `smb-share:server=nas,share=photos`, and the name
/// of the server for a computer over SSH.
pub fn share_name(path: &Path) -> Option<String> {
    let address = ServerAddress::from_gvfs(path.file_name()?.to_str()?)?;
    match address.scheme {
        Scheme::Smb => address.share,
        Scheme::Sftp => Some(address.server()),
    }
}

/// `Ubuntu` for `\\wsl.localhost\Ubuntu`, the folder where Windows shows the files of a Linux
/// distribution. `None` for the folders inside it.
#[cfg(windows)]
pub fn wsl_name(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let (Prefix::UNC(server, name) | Prefix::VerbatimUNC(server, name)) = prefix.kind() else {
        return None;
    };
    let server = server.to_str()?;
    let ours = ["wsl.localhost", "wsl$"]
        .iter()
        .any(|name| server.eq_ignore_ascii_case(name));
    let inside = parts.any(|part| part != Component::RootDir);
    (ours && !inside).then(|| name.to_string_lossy().into_owned())
}

#[cfg(not(windows))]
pub fn wsl_name(_: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mounted_share_has_its_own_name() {
        let path = Path::new("/run/user/1000/gvfs/smb-share:server=nas.local,share=my%20photos");
        assert_eq!(share_name(path).as_deref(), Some("my photos"));
        assert_eq!(share_name(Path::new("/home/ana/photos")), None);
        assert_eq!(
            Place::Folder(path.join("2026")).name(),
            "2026",
            "a folder inside keeps its name"
        );
        let computer = Path::new("/run/user/1000/gvfs/sftp:host=nas.local,user=ana");
        assert_eq!(share_name(computer).as_deref(), Some("nas.local"));
        assert!(mounted_computer(computer).is_some() && mounted_computer(path).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_distribution_has_its_own_name() {
        let name = |path: &str| wsl_name(Path::new(path));
        assert_eq!(name(r"\\wsl.localhost\Ubuntu\").as_deref(), Some("Ubuntu"));
        assert_eq!(name(r"\\wsl$\Debian").as_deref(), Some("Debian"));
        assert_eq!(name(r"\\wsl.localhost\Ubuntu\home"), None);
        assert_eq!(name(r"\\nas\photos"), None);
    }
}
