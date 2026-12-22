//! Which application opens a folder when another one asks: the MIME associations of Linux
//! (`mimeapps.list`). Windows leaves folders to Explorer.

use crate::{DesktopError, State};

#[cfg(target_os = "linux")]
pub use linux::{set, state};

#[cfg(not(target_os = "linux"))]
pub fn state() -> State {
    State::Unsupported
}

#[cfg(not(target_os = "linux"))]
pub fn set(_on: bool) -> Result<(), DesktopError> {
    Err(DesktopError::Unsupported)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    use super::*;
    use crate::{DESKTOP_FILE, installed_entry};

    const SECTION: &str = "[Default Applications]";
    const FOLDER: &str = "inode/directory";

    fn file() -> Result<PathBuf, DesktopError> {
        let folder = dirs::config_dir().ok_or(DesktopError::Unsupported)?;
        Ok(folder.join("mimeapps.list"))
    }

    fn read() -> Result<String, DesktopError> {
        match fs::read_to_string(file()?) {
            Ok(text) => Ok(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether Hórreo is the first choice for folders.
    pub fn state() -> State {
        let first = read()
            .ok()
            .and_then(|text| handlers(&text).into_iter().next());
        match first.as_deref() == Some(DESKTOP_FILE) {
            true => State::On,
            false => State::Off,
        }
    }

    /// Puts Hórreo before the user's current choices, or takes only Hórreo out: the previous
    /// choice, or the one of the system, is back.
    pub fn set(on: bool) -> Result<(), DesktopError> {
        if on && installed_entry().is_none() {
            return Err(DesktopError::NotInstalled);
        }
        let path = file()?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        // Written in place, not replaced: it may be a link to the user's dotfiles.
        fs::write(&path, with_handler(&read()?, on))?;
        // KDE reads a cache of it. Other desktops do not have the tool.
        let _ = Command::new("kbuildsycoca6")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        log::info!("folders open with Hórreo: {on}");
        Ok(())
    }

    /// The line of the folders inside the section, as an index in the lines of `text`.
    fn find(text: &str) -> Option<usize> {
        let mut inside = false;
        text.lines().position(|line| {
            if line.trim_start().starts_with('[') {
                inside = line.trim() == SECTION;
            }
            inside
                && line
                    .split_once('=')
                    .is_some_and(|(key, _)| key.trim() == FOLDER)
        })
    }

    fn handlers(text: &str) -> Vec<String> {
        find(text)
            .and_then(|index| text.lines().nth(index)?.split_once('='))
            .map(|(_, value)| value)
            .unwrap_or_default()
            .split(';')
            .map(str::trim)
            .filter(|handler| !handler.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// `text` with Hórreo as the first handler of folders or without it. Every other line stays.
    fn with_handler(text: &str, on: bool) -> String {
        let mut handlers = handlers(text);
        handlers.retain(|handler| handler != DESKTOP_FILE);
        if on {
            handlers.insert(0, DESKTOP_FILE.to_string());
        }
        let line = (!handlers.is_empty()).then(|| format!("{FOLDER}={};", handlers.join(";")));
        let mut lines: Vec<&str> = text.lines().collect();
        match (find(text), &line) {
            (Some(index), Some(line)) => lines[index] = line,
            (Some(index), None) => {
                lines.remove(index);
            }
            (None, Some(line)) => match lines.iter().position(|line| line.trim() == SECTION) {
                Some(section) => lines.insert(section + 1, line),
                None => lines.extend([SECTION, line]),
            },
            (None, None) => {}
        }
        let mut text = lines.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }

    #[cfg(test)]
    mod tests {
        use pretty_assertions::assert_eq;

        use super::*;

        const BEFORE: &str = "[Added Associations]\ninode/directory=code.desktop;\n\n\
                              [Default Applications]\ntext/plain=ted.desktop\n\
                              inode/directory=org.kde.dolphin.desktop\n";

        #[test]
        fn the_previous_choice_comes_back() {
            let on = with_handler(BEFORE, true);
            assert_eq!(handlers(&on), [DESKTOP_FILE, "org.kde.dolphin.desktop"]);
            assert_eq!(with_handler(&on, true), on, "twice is the same");
            let off = with_handler(&on, false);
            assert_eq!(handlers(&off), ["org.kde.dolphin.desktop"]);
            assert!(off.contains("text/plain=ted.desktop"));
            assert!(off.contains("[Added Associations]\ninode/directory=code.desktop;"));
        }

        #[test]
        fn a_missing_file_or_section_is_created_and_then_left_empty() {
            let on = with_handler("", true);
            assert_eq!(
                on,
                format!("[Default Applications]\ninode/directory={DESKTOP_FILE};\n")
            );
            assert_eq!(with_handler(&on, false), "[Default Applications]\n");
            let on = with_handler("[Default Applications]\na/b=c\n", true);
            assert_eq!(handlers(&on), [DESKTOP_FILE]);
            assert!(on.ends_with("a/b=c\n"));
        }
    }
}
