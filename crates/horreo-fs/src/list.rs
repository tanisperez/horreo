//! The items of a folder.

use std::fs::{self, DirEntry, Metadata};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use horreo_core::{Entry, EntryKind};

/// How far a listing is, for a folder that takes long. Another thread may look at it.
#[derive(Debug, Default)]
pub struct Progress {
    read: AtomicUsize,
    /// Zero until the names are known.
    total: AtomicUsize,
}

impl Progress {
    /// The items read and how many there are, once it is known.
    pub fn get(&self) -> Option<(usize, usize)> {
        let total = self.total.load(Ordering::Relaxed);
        (total > 0).then(|| (self.read.load(Ordering::Relaxed), total))
    }
}

/// Every item of `folder`, hidden ones included, in no order. An item that disappears or cannot
/// be read while listing is still shown, without its size: only the folder itself fails.
pub fn read_folder(folder: &Path) -> io::Result<Vec<Arc<Entry>>> {
    read_folder_telling(folder, &Progress::default())
}

/// [`read_folder`], which tells `progress` how far it is.
pub fn read_folder_telling(folder: &Path, progress: &Progress) -> io::Result<Vec<Arc<Entry>>> {
    let items: Vec<DirEntry> = fs::read_dir(folder)?
        .filter_map(|item| {
            item.map_err(|error| log::debug!("an item of a folder could not be read: {error}"))
                .ok()
        })
        .collect();
    progress.total.store(items.len(), Ordering::Relaxed);
    let read = |items: &[DirEntry]| -> Vec<Arc<Entry>> {
        items
            .iter()
            .map(|item| {
                let entry = Arc::new(entry(item));
                progress.read.fetch_add(1, Ordering::Relaxed);
                entry
            })
            .collect()
    };
    // The names come together, but Linux gives the size and the date of each file apart. Windows
    // gives everything at once.
    let threads = std::thread::available_parallelism().map_or(1, |threads| threads.get().min(8));
    if cfg!(windows) || items.len() < PARALLEL || threads == 1 {
        return Ok(read(&items));
    }
    Ok(std::thread::scope(|scope| {
        let parts: Vec<_> = items
            .chunks(items.len().div_ceil(threads))
            .map(|part| scope.spawn(move || read(part)))
            .collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().unwrap_or_default())
            .collect()
    }))
}

/// Items from which several threads read faster than one.
const PARALLEL: usize = 2000;

pub(crate) fn entry(item: &DirEntry) -> Entry {
    let path = item.path();
    let symlink = item.file_type().is_ok_and(|kind| kind.is_symlink());
    // `DirEntry::metadata` does not follow a link, and on Windows costs no extra call.
    let own = item.metadata().ok();
    let metadata = match symlink {
        true => fs::metadata(&path).ok().or_else(|| own.clone()),
        false => own.clone(),
    };
    let name = item.file_name().to_string_lossy().into_owned();
    build(name, path, symlink, own.as_ref(), metadata.as_ref())
}

/// The entry of one path, for what is not listed from its folder.
pub fn read_entry(path: &Path) -> io::Result<Entry> {
    let own = fs::symlink_metadata(path)?;
    let symlink = own.is_symlink();
    let metadata = fs::metadata(path).unwrap_or_else(|_| own.clone());
    let name = horreo_core::crumbs::name_of(path);
    Ok(build(
        name,
        path.to_path_buf(),
        symlink,
        Some(&own),
        Some(&metadata),
    ))
}

fn build(
    name: String,
    path: std::path::PathBuf,
    symlink: bool,
    own: Option<&Metadata>,
    metadata: Option<&Metadata>,
) -> Entry {
    let kind = match metadata.is_some_and(Metadata::is_dir) {
        true => EntryKind::Folder,
        false => EntryKind::File,
    };
    Entry {
        hidden: is_hidden(&name, own),
        size: metadata
            .filter(|_| kind == EntryKind::File)
            .map(Metadata::len),
        modified: metadata.and_then(|metadata| metadata.modified().ok()),
        name,
        path,
        kind,
        symlink,
    }
}

/// Whether an item is hidden, without asking the disk again.
pub(crate) fn is_hidden_item(item: &DirEntry) -> bool {
    // Only Windows needs it, and there it came with the name.
    let own = match cfg!(windows) {
        true => item.metadata().ok(),
        false => None,
    };
    is_hidden(&item.file_name().to_string_lossy(), own.as_ref())
}

#[cfg(windows)]
fn is_hidden(name: &str, metadata: Option<&Metadata>) -> bool {
    use std::os::windows::fs::MetadataExt;
    /// `FILE_ATTRIBUTE_HIDDEN` and `FILE_ATTRIBUTE_SYSTEM`.
    const HIDDEN: u32 = 0x2 | 0x4;
    name.starts_with('.')
        || metadata.is_some_and(|metadata| metadata.file_attributes() & HIDDEN != 0)
}

#[cfg(not(windows))]
fn is_hidden(name: &str, _metadata: Option<&Metadata>) -> bool {
    name.starts_with('.')
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_lists_files_folders_and_hidden_items() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "hello").unwrap();
        fs::write(dir.path().join(".hidden"), "").unwrap();
        fs::create_dir(dir.path().join("Docs")).unwrap();
        let mut entries = read_folder(dir.path()).unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        assert!(entries[0].hidden);
        assert!(entries[1].is_folder());
        assert_eq!(entries[1].size, None);
        assert_eq!(entries[2].size, Some(5));
        assert_eq!(read_entry(&entries[2].path).unwrap(), *entries[2]);
    }

    #[test]
    fn a_large_folder_lists_every_item_once() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..PARALLEL + 5 {
            fs::write(dir.path().join(index.to_string()), "x").unwrap();
        }
        let progress = Progress::default();
        assert_eq!(progress.get(), None);
        let mut entries = read_folder_telling(dir.path(), &progress).unwrap();
        assert_eq!(progress.get(), Some((PARALLEL + 5, PARALLEL + 5)));
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries.dedup();
        assert_eq!(entries.len(), PARALLEL + 5);
        assert!(entries.iter().all(|entry| entry.size == Some(1)));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_what_it_points_to_and_a_broken_one_is_a_file() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("real")).unwrap();
        symlink(dir.path().join("real"), dir.path().join("link")).unwrap();
        symlink("nowhere", dir.path().join("broken")).unwrap();
        let entries = read_folder(dir.path()).unwrap();
        let find = |name: &str| entries.iter().find(|entry| entry.name == name).unwrap();
        assert!(find("link").symlink && find("link").is_folder());
        assert!(find("broken").symlink && !find("broken").is_folder());
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_folder(&dir.path().join("gone")).is_err());
    }
}
