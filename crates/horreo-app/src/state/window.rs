//! The size of the window, remembered in `<config dir>/horreo/window.toml` with the width of the
//! side bar and of the columns of the list. The position is left to the window manager (Wayland does not allow choosing it).
//! Errors are only logged.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use telaio_app::window::SavedSize;

use super::columns::ListWidths;
use super::config::config_dir;

const WINDOW_FILE: &str = "window.toml";

/// The window as it was left, in logical pixels. A maximized one keeps the size it goes back to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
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

impl WindowState {
    pub fn size(&self) -> SavedSize {
        SavedSize {
            width: self.width,
            height: self.height,
            maximized: self.maximized,
        }
    }

    pub fn with_size(self, size: SavedSize) -> Self {
        WindowState {
            width: size.width,
            height: size.height,
            maximized: size.maximized,
            ..self
        }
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
        .filter(|state| state.size().is_usable())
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
}
