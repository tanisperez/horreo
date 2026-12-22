//! Creating and renaming one item, and taking back a transfer. None of them ever overwrites.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use horreo_core::name::{self, NameError};

use crate::transfer::{free_path, same_device};

/// Why an item could not be created or renamed.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error(transparent)]
    Name(#[from] NameError),
    #[error("the name is already taken")]
    Taken,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Creates a folder called `name` in `folder`, or `name (2)` when it is taken.
pub fn create_folder(folder: &Path, name: &str) -> Result<PathBuf, EditError> {
    name::check(name, cfg!(windows))?;
    let path = free_path(&folder.join(name), true);
    fs::create_dir(&path)?;
    Ok(path)
}

/// Creates an empty file called `name` in `folder`, or `name (2)` when it is taken.
pub fn create_file(folder: &Path, name: &str) -> Result<PathBuf, EditError> {
    name::check(name, cfg!(windows))?;
    let path = free_path(&folder.join(name), false);
    File::options().write(true).create_new(true).open(&path)?;
    Ok(path)
}

/// Gives `path` another name in its folder and returns its new path.
pub fn rename(path: &Path, name: &str) -> Result<PathBuf, EditError> {
    name::check(name, cfg!(windows))?;
    let target = path.with_file_name(name);
    if target == path {
        return Ok(target);
    }
    if fs::symlink_metadata(&target).is_ok() && !only_case_changes(path, &target) {
        return Err(EditError::Taken);
    }
    fs::rename(path, &target)?;
    Ok(target)
}

/// `photo.jpg` to `Photo.jpg` on a disk that does not tell them apart: the name is "taken" by the
/// very same file.
fn only_case_changes(path: &Path, target: &Path) -> bool {
    let lower = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
    };
    lower(path) == lower(target)
        && match (fs::canonicalize(path), fs::canonicalize(target)) {
            (Ok(path), Ok(target)) => path == target,
            _ => false,
        }
}

/// Deletes items for good, with all they hold, and returns the ones it could not. Links are
/// deleted, never followed. The app asks first.
pub fn delete(paths: &[PathBuf]) -> Vec<(PathBuf, io::Error)> {
    paths
        .iter()
        .filter_map(|path| delete_one(path).err().map(|error| (path.clone(), error)))
        .collect()
}

fn delete_one(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        return fs::remove_dir_all(path);
    }
    match fs::remove_file(path) {
        // On Windows a link to a folder is removed as a folder.
        Err(_) if cfg!(windows) && kind.is_symlink() => fs::remove_dir(path),
        result => result,
    }
}

/// Moves items back to where they were, last first. Stops at the first one whose place is taken
/// or that is on another disk now.
pub fn move_back(placed: &[(PathBuf, PathBuf)]) -> Result<(), EditError> {
    for (original, current) in placed.iter().rev() {
        if fs::symlink_metadata(original).is_ok() {
            return Err(EditError::Taken);
        }
        let parent = original.parent().unwrap_or(original);
        if !same_device(current, parent) {
            return Err(io::Error::from(io::ErrorKind::CrossesDevices).into());
        }
        fs::rename(current, original)?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn deleting_a_link_leaves_what_it_points_to() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), "a").unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        let missing = dir.path().join("missing");
        let failed = delete(&[link.clone(), missing.clone()]);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].0, missing);
        assert!(!link.exists());
        assert!(folder.join("a.txt").exists());
        assert!(delete(std::slice::from_ref(&folder)).is_empty());
        assert!(!folder.exists());
    }

    #[test]
    fn a_new_item_takes_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        assert!(create_folder(dir.path(), "New").unwrap().ends_with("New"));
        let second = create_folder(dir.path(), "New").unwrap();
        assert!(second.ends_with("New (2)"));
        assert!(create_file(dir.path(), "a.txt").unwrap().is_file());
        assert!(matches!(
            create_folder(dir.path(), "a/b"),
            Err(EditError::Name(NameError::Character))
        ));
    }

    #[test]
    fn a_rename_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        fs::write(&a, "a").unwrap();
        fs::write(dir.path().join("b.txt"), "b").unwrap();
        assert!(matches!(rename(&a, "b.txt"), Err(EditError::Taken)));
        assert_eq!(rename(&a, "a.txt").unwrap(), a);
        let renamed = rename(&a, "A.txt").unwrap();
        assert_eq!(fs::read_to_string(renamed).unwrap(), "a");
        assert_eq!(fs::read_to_string(dir.path().join("b.txt")).unwrap(), "b");
    }

    #[test]
    fn a_move_goes_back_unless_its_place_is_taken() {
        let dir = tempfile::tempdir().unwrap();
        let (original, current) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&current, "x").unwrap();
        let placed = [(original.clone(), current.clone())];
        move_back(&placed).unwrap();
        assert!(original.exists() && !current.exists());
        fs::write(&current, "other").unwrap();
        assert!(matches!(move_back(&placed), Err(EditError::Taken)));
    }
}
