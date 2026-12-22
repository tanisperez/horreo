//! Finding files by name under a folder.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use horreo_core::Entry;

use crate::list;

/// Matches after which a search stops: nobody reads further, and the list stays light.
pub const LIMIT: usize = 2000;

/// How a search ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    /// There were more than [`LIMIT`] matches.
    Limited,
    Cancelled,
}

/// Looks for `text` in the names under `folder`, ignoring case, and gives each folder's matches to
/// `found` as they come. Close folders are read first. Links are listed but not entered, so a
/// loop never hangs it, and hidden folders are only entered with `hidden`. `accepts` narrows the
/// matches.
pub fn search(
    folder: &Path,
    text: &str,
    hidden: bool,
    cancel: &AtomicBool,
    accepts: impl Fn(&Entry) -> bool,
    mut found: impl FnMut(Vec<Arc<Entry>>),
) -> Outcome {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Outcome::Finished;
    }
    let mut pending: VecDeque<PathBuf> = VecDeque::from([folder.to_path_buf()]);
    let mut count = 0;
    while let Some(folder) = pending.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return Outcome::Cancelled;
        }
        // A folder without permission is skipped, as every search does.
        let Ok(items) = fs::read_dir(&folder) else {
            continue;
        };
        let mut matches = Vec::new();
        for item in items.flatten() {
            if !hidden && list::is_hidden_item(&item) {
                continue;
            }
            // The type comes with the name. The size and the date are only read for a match.
            if item.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push_back(item.path());
            }
            let name = item.file_name();
            if name.to_string_lossy().to_lowercase().contains(&text) {
                let entry = list::entry(&item);
                if accepts(&entry) {
                    matches.push(Arc::new(entry));
                }
            }
        }
        matches.truncate(LIMIT - count);
        count += matches.len();
        if !matches.is_empty() {
            found(matches);
        }
        if count >= LIMIT {
            return Outcome::Limited;
        }
    }
    Outcome::Finished
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;

    use super::*;

    fn names(folder: &Path, text: &str, hidden: bool) -> Vec<String> {
        let mut all = Vec::new();
        let outcome = search(
            folder,
            text,
            hidden,
            &AtomicBool::new(false),
            |_| true,
            |found| {
                all.extend(found.iter().map(|entry| entry.name.clone()));
            },
        );
        assert_eq!(outcome, Outcome::Finished);
        all
    }

    #[test]
    fn names_are_found_at_any_depth_the_closest_first() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Docs/2026")).unwrap();
        fs::create_dir(dir.path().join(".cache")).unwrap();
        fs::write(dir.path().join("Docs/2026/Factura mayo.pdf"), "").unwrap();
        fs::write(dir.path().join("factura.txt"), "").unwrap();
        fs::write(dir.path().join(".cache/factura.tmp"), "").unwrap();
        assert_eq!(
            names(dir.path(), "FACTURA", false),
            ["factura.txt", "Factura mayo.pdf"]
        );
        assert_eq!(names(dir.path(), "factura", true).len(), 3);
        assert!(names(dir.path(), "  ", true).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_parent_does_not_loop() {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("loop")).unwrap();
        assert_eq!(names(dir.path(), "loop", false), ["loop"]);
    }

    #[test]
    fn a_cancelled_search_stops() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = search(
            dir.path(),
            "a",
            false,
            &AtomicBool::new(true),
            |_| true,
            |_| {},
        );
        assert_eq!(outcome, Outcome::Cancelled);
    }
}
