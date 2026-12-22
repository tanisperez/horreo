//! The files of the clipboard, shared with the other file managers. Blocking: reading waits for
//! the application that copied them.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use arboard::Clipboard;

/// Kept while the app runs: on X11 and Wayland the copied files are served from this process.
static CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

fn with<T>(
    run: impl FnOnce(&mut Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, arboard::Error> {
    let mut clipboard = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
    let clipboard = match &mut *clipboard {
        Some(clipboard) => clipboard,
        empty => empty.insert(Clipboard::new()?),
    };
    run(clipboard)
}

/// Copies files for any application to paste. `false` when the system did not take them.
pub fn write(paths: &[PathBuf]) -> bool {
    with(|clipboard| clipboard.set().file_list(paths))
        .map_err(|error| log::warn!("the files could not go to the clipboard: {error}"))
        .is_ok()
}

/// The files copied in any application, empty when there is something else.
pub fn read() -> Vec<PathBuf> {
    with(|clipboard| clipboard.get().file_list())
        .map_err(|error| log::debug!("the clipboard has no files: {error}"))
        .unwrap_or_default()
}
