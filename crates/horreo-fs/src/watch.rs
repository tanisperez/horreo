//! Knowing when a folder on screen changes, without looking at it on a timer.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Watches the folders on screen, only their own items.
pub struct FolderWatcher {
    watcher: Option<RecommendedWatcher>,
    watched: HashSet<PathBuf>,
}

impl FolderWatcher {
    /// Calls `changed` from another thread with a path that was created, removed, renamed or
    /// written. Without a watcher (the system's limit reached) folders refresh only by hand.
    pub fn new(changed: impl Fn(PathBuf) + Send + 'static) -> Self {
        let watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
                Ok(event) if !matches!(event.kind, EventKind::Access(_)) => {
                    event.paths.into_iter().for_each(&changed);
                }
                Ok(_) => {}
                Err(error) => log::warn!("the folder watcher failed: {error}"),
            })
            .map_err(|error| log::warn!("folders will not refresh by themselves: {error}"))
            .ok();
        FolderWatcher {
            watcher,
            watched: HashSet::new(),
        }
    }

    /// Whether the changes of `folder` are announced.
    pub fn watches(&self, folder: &Path) -> bool {
        self.watched.contains(folder)
    }

    /// Watches exactly `folders`, letting go of the ones it no longer needs.
    pub fn watch(&mut self, folders: impl IntoIterator<Item = PathBuf>) {
        let Some(watcher) = &mut self.watcher else {
            return;
        };
        let wanted: HashSet<PathBuf> = folders.into_iter().collect();
        for folder in self.watched.difference(&wanted) {
            // It fails when the folder is gone, and then there is nothing to let go.
            let _ = watcher.unwatch(folder);
        }
        let mut watched: HashSet<PathBuf> = self.watched.intersection(&wanted).cloned().collect();
        for folder in wanted.difference(&self.watched) {
            match watcher.watch(folder, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    watched.insert(folder.clone());
                }
                Err(error) => log::debug!("a folder cannot be watched: {error}"),
            }
        }
        self.watched = watched;
    }
}

/// Whether a change of `path` shows in the list of `folder`.
pub fn affects(path: &Path, folder: &Path) -> bool {
    path == folder || path.parent() == Some(folder)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_new_file_is_announced_and_an_unwatched_folder_is_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        let (send, receive) = mpsc::channel();
        let mut watcher = FolderWatcher::new(move |path| {
            let _ = send.send(path);
        });
        watcher.watch([folder.clone()]);
        fs::write(folder.join("a.txt"), "a").unwrap();
        let path = receive.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(affects(&path, &folder));

        watcher.watch([]);
        while receive.recv_timeout(Duration::from_millis(200)).is_ok() {}
        fs::write(folder.join("b.txt"), "b").unwrap();
        assert!(receive.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
