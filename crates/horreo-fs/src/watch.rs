//! Knowing when a folder on screen changes, without looking at it on a timer.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// A folder that takes longer than this to be watched may have changed after it was listed.
const SLOW: Duration = Duration::from_millis(50);

/// Watches the folders on screen, only their own items. Watching opens the folder, which takes
/// seconds in a network that does not answer or in a stopped Linux distribution, so a thread does
/// it. It sleeps until the folders on screen change, and ends with this.
pub struct FolderWatcher {
    wanted: Option<Sender<HashSet<PathBuf>>>,
    watched: Arc<Mutex<HashSet<PathBuf>>>,
}

impl FolderWatcher {
    /// Calls `changed` from another thread with a path that was created, removed, renamed or
    /// written. Without a watcher (the system's limit reached) folders refresh only by hand.
    pub fn new(changed: impl Fn(PathBuf) + Clone + Send + 'static) -> Self {
        let announce = changed.clone();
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
        let watched = Arc::new(Mutex::new(HashSet::new()));
        let wanted = watcher.and_then(|watcher| {
            let (send, receive) = mpsc::channel();
            let watched = watched.clone();
            thread::Builder::new()
                .name("folder-watcher".into())
                .spawn(move || follow(watcher, &receive, &watched, announce))
                .map_err(|error| log::warn!("folders will not refresh by themselves: {error}"))
                .ok()
                .map(|_| send)
        });
        FolderWatcher { wanted, watched }
    }

    /// Whether the changes of `folder` are announced.
    pub fn watches(&self, folder: &Path) -> bool {
        self.watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(folder)
    }

    /// Watches exactly `folders`, letting go of the ones it no longer needs. It does not wait.
    pub fn watch(&self, folders: impl IntoIterator<Item = PathBuf>) {
        if let Some(wanted) = &self.wanted {
            // It fails when the thread is gone, and folders then refresh by hand.
            let _ = wanted.send(folders.into_iter().collect());
        }
    }
}

/// Keeps `watched` as the last folders asked for, until the other side is gone.
fn follow(
    mut watcher: RecommendedWatcher,
    wanted: &Receiver<HashSet<PathBuf>>,
    watched: &Mutex<HashSet<PathBuf>>,
    announce: impl Fn(PathBuf),
) {
    let lock = || watched.lock().unwrap_or_else(PoisonError::into_inner);
    while let Ok(first) = wanted.recv() {
        // Only the last ones matter after a folder that took its time.
        let wanted = wanted.try_iter().last().unwrap_or(first);
        let current = lock().clone();
        for folder in current.difference(&wanted) {
            lock().remove(folder);
            // It fails when the folder is gone, and then there is nothing to let go.
            let _ = watcher.unwatch(folder);
        }
        for folder in wanted.difference(&current) {
            let start = Instant::now();
            match watcher.watch(folder, RecursiveMode::NonRecursive) {
                Ok(()) => {
                    lock().insert(folder.clone());
                    if start.elapsed() > SLOW {
                        announce(folder.clone());
                    }
                }
                Err(error) => log::debug!("a folder cannot be watched: {error}"),
            }
        }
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

    use super::*;

    #[test]
    fn a_new_file_is_announced_and_an_unwatched_folder_is_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let folder = fs::canonicalize(dir.path()).unwrap();
        let (send, receive) = mpsc::channel();
        let watcher = FolderWatcher::new(move |path| {
            let _ = send.send(path);
        });
        let wait = |on: bool| {
            let start = Instant::now();
            while watcher.watches(&folder) != on {
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            }
        };
        watcher.watch([folder.clone()]);
        wait(true);
        fs::write(folder.join("a.txt"), "a").unwrap();
        let path = receive.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(affects(&path, &folder));

        watcher.watch([]);
        wait(false);
        while receive.recv_timeout(Duration::from_millis(200)).is_ok() {}
        fs::write(folder.join("b.txt"), "b").unwrap();
        assert!(receive.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
