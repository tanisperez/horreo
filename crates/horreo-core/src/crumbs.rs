//! The path of a folder as the clickable parts of the status bar, and its ancestors as the
//! columns of the column view.

use std::path::{Path, PathBuf};

/// One part of the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    /// The place it starts from, which the app names and draws with its own icon, or `None` for
    /// a folder inside it.
    pub root: bool,
    pub name: String,
    pub path: PathBuf,
}

/// The parts of `folder`, from the deepest of `roots` (the home folder, a disk, a network share)
/// that holds it. Without any, from the root of the file system.
pub fn crumbs<'a>(folder: &Path, roots: impl IntoIterator<Item = &'a Path>) -> Vec<Crumb> {
    let root = roots
        .into_iter()
        .filter(|root| folder.starts_with(root))
        .max_by_key(|root| root.components().count());
    let mut parts: Vec<Crumb> = folder
        .ancestors()
        .take_while(|path| root.is_none_or(|root| path.starts_with(root)))
        .filter(|path| !path.as_os_str().is_empty())
        .map(|path| Crumb {
            root: false,
            name: name_of(path),
            path: path.to_path_buf(),
        })
        .collect();
    parts.reverse();
    if let Some(first) = parts.first_mut() {
        first.root = true;
    }
    parts
}

/// The last part of a path, or the whole of a root (`/`, `C:\`).
pub fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn names(folder: &str, roots: &[&str]) -> Vec<String> {
        crumbs(Path::new(folder), roots.iter().map(Path::new))
            .into_iter()
            .map(|crumb| crumb.name)
            .collect()
    }

    #[test]
    fn the_path_starts_at_the_deepest_place_that_holds_it() {
        let roots = ["/", "/home/ana", "/run/media/ana/KINGSTON"];
        assert_eq!(
            names("/home/ana/Docs/Trips", &roots),
            ["ana", "Docs", "Trips"]
        );
        assert_eq!(names("/run/media/ana/KINGSTON", &roots), ["KINGSTON"]);
        assert_eq!(names("/etc/ssh", &roots), ["/", "etc", "ssh"]);
        assert_eq!(names("/home/anabel", &roots), ["/", "home", "anabel"]);
    }

    #[test]
    fn only_the_first_part_is_the_root() {
        let parts = crumbs(Path::new("/home/ana/Docs"), [Path::new("/home/ana")]);
        assert!(parts[0].root);
        assert!(!parts[1].root);
        assert_eq!(parts[1].path, Path::new("/home/ana/Docs"));
    }
}
