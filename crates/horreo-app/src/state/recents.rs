//! The last folders visited, for the switcher of the title bar, in `<config dir>/horreo/recents.toml`.
//! Errors are only logged.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::config::config_dir;

const RECENTS_FILE: &str = "recents.toml";
/// How many folders are remembered.
const MAX_RECENTS: usize = 20;

/// The recent folders, the last one first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recents {
    #[serde(default)]
    pub folders: Vec<PathBuf>,
}

impl Recents {
    pub fn add(&mut self, folder: &Path) {
        self.remove(folder);
        self.folders.insert(0, folder.to_path_buf());
        self.folders.truncate(MAX_RECENTS);
    }

    pub fn remove(&mut self, folder: &Path) {
        self.folders.retain(|recent| recent != folder);
    }
}

pub fn load() -> Recents {
    config_dir()
        .and_then(|base| fs::read_to_string(base.join(RECENTS_FILE)).ok())
        .and_then(|text| {
            toml::from_str(&text)
                .map_err(|error| log::warn!("ignoring {RECENTS_FILE}: {error}"))
                .ok()
        })
        .unwrap_or_default()
}

/// Blocking: call it in the background.
pub fn save(recents: &Recents) {
    let Some(base) = config_dir() else {
        return;
    };
    let result = toml::to_string(recents)
        .map_err(|error| error.to_string())
        .and_then(|text| {
            fs::create_dir_all(&base).map_err(|error| error.to_string())?;
            fs::write(base.join(RECENTS_FILE), text).map_err(|error| error.to_string())
        });
    if let Err(error) = result {
        log::warn!("cannot save {RECENTS_FILE}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_folder_goes_first_once() {
        let mut recents = Recents::default();
        for number in 0..30 {
            recents.add(Path::new(&format!("/f{number}")));
        }
        recents.add(Path::new("/f20"));
        assert_eq!(recents.folders.len(), MAX_RECENTS);
        assert_eq!(recents.folders[0], Path::new("/f20"));
        assert_eq!(recents.folders[1], Path::new("/f29"));
        recents.remove(Path::new("/f29"));
        assert_eq!(recents.folders[1], Path::new("/f28"));
    }
}
