//! The size of the window, remembered in `<config dir>/horreo/window.toml` with the width of the
//! side bar and of the columns of the list. The position is left to the window manager (Wayland does not allow choosing it).
//! Errors are only logged.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::columns::ListWidths;
use super::config::config_dir;

const WINDOW_FILE: &str = "window.toml";

/// The window as it was left, in logical pixels. A maximized one keeps the size it goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<ListWidths>,
}

/// Whether a window can have this size. A minimized one on Windows reports a negative size.
pub fn usable_size(width: f32, height: f32) -> bool {
    width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0
}

impl WindowState {
    /// The size to open with: as saved, inside the display and never under the minimum.
    pub fn fitted(&self, visible: Option<(f32, f32)>, min: (f32, f32)) -> (f32, f32) {
        let (max_width, max_height) = visible.unwrap_or((f32::MAX, f32::MAX));
        (
            self.width.min(max_width).max(min.0),
            self.height.min(max_height).max(min.1),
        )
    }
}

/// Loads the saved window, `None` the first time or when the file is unreadable.
pub fn load() -> Option<WindowState> {
    read(&config_dir()?)
}

/// Saves the window, when it closes.
pub fn save(state: &WindowState) {
    if let Some(base) = config_dir() {
        write(&base, state);
    }
}

fn read(base: &Path) -> Option<WindowState> {
    let content = fs::read_to_string(base.join(WINDOW_FILE)).ok()?;
    toml::from_str::<WindowState>(&content)
        .map_err(|error| log::warn!("ignoring {WINDOW_FILE}: {error}"))
        .ok()
        .filter(|state| usable_size(state.width, state.height))
}

fn write(base: &Path, state: &WindowState) {
    let result = toml::to_string(state)
        .map_err(|error| error.to_string())
        .and_then(|text| {
            fs::create_dir_all(base).map_err(|error| error.to_string())?;
            fs::write(base.join(WINDOW_FILE), text).map_err(|error| error.to_string())
        });
    if let Err(error) = result {
        log::warn!("cannot save {WINDOW_FILE}: {error}");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn state(width: f32, height: f32) -> WindowState {
        WindowState {
            width,
            height,
            maximized: false,
            sidebar_width: Some(230.0),
            list: Some(ListWidths::default()),
        }
    }

    #[test]
    fn round_trip_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        write(dir.path(), &state(1100.5, 700.0));
        assert_eq!(read(dir.path()), Some(state(1100.5, 700.0)));
        write(dir.path(), &state(-16.0, -8.0));
        assert_eq!(read(dir.path()), None, "a minimized window");
    }

    #[test]
    fn the_size_fits_the_display_and_the_minimum() {
        let min = (720.0, 480.0);
        let fitted = |width, height, visible| state(width, height).fitted(visible, min);
        assert_eq!(fitted(1100.0, 700.0, None), (1100.0, 700.0));
        assert_eq!(
            fitted(2500.0, 1400.0, Some((1920.0, 1080.0))),
            (1920.0, 1080.0)
        );
        assert_eq!(fitted(100.0, 100.0, None), min);
    }
}
