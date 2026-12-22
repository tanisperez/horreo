//! The system trash: sending items to it, and what it holds on Linux and Windows.

use std::path::{Path, PathBuf};

/// The trash refused something, with its own explanation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct TrashError(String);

impl From<trash::Error> for TrashError {
    fn from(error: trash::Error) -> Self {
        TrashError(error.to_string())
    }
}

/// Moves each path to the trash and returns the ones that could not go, with the reason. Nothing
/// is ever deleted for good as a fallback: a network folder without a trash fails here.
pub fn send(paths: &[PathBuf]) -> Vec<(PathBuf, TrashError)> {
    paths
        .iter()
        .filter_map(|path| trash::delete(path).err().map(|e| (path.clone(), e.into())))
        .collect()
}

/// Something in the trash.
#[cfg(any(windows, target_os = "linux"))]
#[derive(Debug, Clone)]
pub struct Trashed {
    pub name: String,
    pub original: PathBuf,
    /// Seconds since 1970, or negative when the trash does not know.
    pub deleted: i64,
    item: trash::TrashItem,
}

#[cfg(any(windows, target_os = "linux"))]
impl Trashed {
    /// Where the trash keeps the file.
    pub fn stored(&self) -> PathBuf {
        let id = PathBuf::from(&self.item.id);
        if cfg!(windows) {
            return id;
        }
        // The id is `info/name.trashinfo`, and the file is `files/name`.
        let files = id.parent().and_then(Path::parent).map(|p| p.join("files"));
        match (files, id.file_stem()) {
            (Some(files), Some(name)) => files.join(name),
            _ => id,
        }
    }

    /// The item as the views show it: under its old name, with the day it was deleted.
    pub fn entry(&self) -> horreo_core::Entry {
        let path = self.stored();
        let stored = crate::list::read_entry(&path).ok();
        let deleted = u64::try_from(self.deleted).ok();
        horreo_core::Entry {
            name: self.name.clone(),
            kind: stored
                .as_ref()
                .map_or(horreo_core::EntryKind::File, |entry| entry.kind),
            size: stored.as_ref().and_then(|entry| entry.size),
            modified: deleted
                .map(|seconds| std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds)),
            hidden: false,
            symlink: stored.is_some_and(|entry| entry.symlink),
            path,
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod contents {
    use super::*;
    use trash::os_limited;

    /// What the trash holds, the newest first.
    pub fn list() -> Result<Vec<Trashed>, TrashError> {
        let mut items: Vec<Trashed> = os_limited::list()?
            .into_iter()
            .map(|item| Trashed {
                name: item.name.to_string_lossy().into_owned(),
                original: item.original_path(),
                deleted: item.time_deleted,
                item,
            })
            .collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.deleted));
        Ok(items)
    }

    /// Puts items back where they were. Fails, and overwrites nothing, when a place is taken.
    pub fn restore(items: Vec<Trashed>) -> Result<(), TrashError> {
        Ok(os_limited::restore_all(
            items.into_iter().map(|item| item.item),
        )?)
    }

    /// Deletes items for good. The app asks first.
    pub fn purge(items: Vec<Trashed>) -> Result<(), TrashError> {
        Ok(os_limited::purge_all(
            items.into_iter().map(|item| item.item),
        )?)
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub use contents::{list, purge, restore};

/// The newest item of `items` that was at `original`: what Undo restores.
#[cfg(any(windows, target_os = "linux"))]
pub fn newest_of(items: &[Trashed], original: &Path) -> Option<Trashed> {
    items
        .iter()
        .filter(|item| item.original == original)
        .max_by_key(|item| item.deleted)
        .cloned()
}

/// The folder to watch for changes in the trash. Windows keeps one per disk and has none to name.
pub fn folder() -> Option<PathBuf> {
    match cfg!(target_os = "linux") {
        true => dirs::data_dir().map(|data| data.join("Trash/files")),
        false => None,
    }
}
