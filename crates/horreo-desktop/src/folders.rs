//! Which application opens a folder when another one asks: the MIME associations of Linux
//! (`mimeapps.list`) and the command of folders in the registry of Windows.
//!
//! On Windows, "Show in folder" opens the folder with that command too, and only then says which
//! file to select: [`asked_files`] receives it.

use crate::{DesktopError, State};

#[cfg(target_os = "linux")]
pub(crate) use linux::set_handler;
#[cfg(target_os = "linux")]
pub use linux::{set, state};

#[cfg(windows)]
pub use windows::{Asked, asked_files, open_in_explorer, set, state};

#[cfg(not(any(windows, target_os = "linux")))]
pub fn state() -> State {
    State::Unsupported
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn set(_on: bool) -> Result<(), DesktopError> {
    Err(DesktopError::Unsupported)
}

/// The option that Windows adds to the folder it opens.
pub const FROM_WINDOWS: &str = "--from-windows";

#[cfg(windows)]
mod windows {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    use telaio_app::shell_window;
    pub use telaio_app::shell_window::Asked;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::*;

    /// The class of everything that opens as a folder: folders, disks and the places of Windows.
    const CLASS: &str = r"Software\Classes\Folder\shell";
    const VERBS: [&str; 2] = ["open", "explore"];
    /// Empty, it leaves the one of Explorer without effect.
    const DELEGATE: &str = "DelegateExecute";
    /// How long another application may take to say which file it wants.
    const WAIT: Duration = Duration::from_secs(5);

    fn key(verb: &str) -> String {
        format!(r"{CLASS}\{verb}\command")
    }

    /// What Windows runs. The path of a disk ends in a backslash, which would escape the closing
    /// quote: the dot after it makes it safe.
    fn command(exe: &Path) -> String {
        format!(r#""{}" {FROM_WINDOWS} "%1\.""#, exe.display())
    }

    fn is_ours(user: &RegKey, verb: &str) -> bool {
        user.open_subkey(key(verb))
            .and_then(|key| key.get_value::<String, _>(""))
            .is_ok_and(|command| command.contains(FROM_WINDOWS))
    }

    pub fn state() -> State {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        match VERBS.iter().all(|verb| is_ours(&user, verb)) {
            true => State::On,
            false => State::Off,
        }
    }

    pub fn set(on: bool) -> Result<(), DesktopError> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        if on {
            let command = command(&std::env::current_exe()?);
            for verb in VERBS {
                let (key, _) = user.create_subkey(key(verb))?;
                key.set_value(DELEGATE, &"")?;
                key.set_value("", &command)?;
            }
        } else {
            // Without the key of the user, the one of Explorer is back.
            for verb in VERBS.iter().filter(|verb| is_ours(&user, verb)) {
                user.delete_subkey_all(format!(r"{CLASS}\{verb}"))?;
            }
        }
        log::info!("folders open with Hórreo: {on}");
        Ok(())
    }

    /// The files that the application that opened `folder` wants to show, as it asks for them.
    pub fn asked_files(folder: PathBuf) -> async_channel::Receiver<Asked> {
        let (send, receive) = async_channel::unbounded();
        std::thread::spawn(move || {
            let answered = shell_window::answer(&folder, WAIT, move |asked| {
                let _ = send.try_send(asked);
            });
            if let Err(error) = answered {
                log::warn!("Windows cannot ask for a file of this window: {error}");
            }
        });
        receive
    }

    /// Opens a place of Windows that is not a folder, such as `::{GUID}`.
    pub fn open_in_explorer(place: &str) -> io::Result<()> {
        Command::new("explorer.exe")
            .arg(format!("shell:{place}"))
            .spawn()
            .map(|_| ())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::io;
    use std::path::PathBuf;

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
            .and_then(|text| handlers(&text, FOLDER).into_iter().next());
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
        write(&with_handler(&read()?, FOLDER, DESKTOP_FILE, on))?;
        log::info!("folders open with Hórreo: {on}");
        Ok(())
    }

    /// Makes the application of `entry` the first choice for a type of file.
    pub(crate) fn set_handler(mime: &str, entry: &str) -> Result<(), DesktopError> {
        write(&with_handler(&read()?, mime, entry, true))?;
        log::info!("{mime} opens with {entry}");
        Ok(())
    }

    fn write(text: &str) -> Result<(), DesktopError> {
        let path = file()?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        // Written in place, not replaced: it may be a link to the user's dotfiles.
        fs::write(&path, text)?;
        crate::refresh_catalogue();
        Ok(())
    }

    /// The line of `mime` inside the section, as an index in the lines of `text`.
    fn find(text: &str, mime: &str) -> Option<usize> {
        let mut inside = false;
        text.lines().position(|line| {
            if line.trim_start().starts_with('[') {
                inside = line.trim() == SECTION;
            }
            inside
                && line
                    .split_once('=')
                    .is_some_and(|(key, _)| key.trim() == mime)
        })
    }

    fn handlers(text: &str, mime: &str) -> Vec<String> {
        find(text, mime)
            .and_then(|index| text.lines().nth(index)?.split_once('='))
            .map(|(_, value)| value)
            .unwrap_or_default()
            .split(';')
            .map(str::trim)
            .filter(|handler| !handler.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// `text` with `entry` as the first handler of `mime` or without it. Every other line stays.
    fn with_handler(text: &str, mime: &str, entry: &str, on: bool) -> String {
        let mut handlers = handlers(text, mime);
        handlers.retain(|handler| handler != entry);
        if on {
            handlers.insert(0, entry.to_string());
        }
        let line = (!handlers.is_empty()).then(|| format!("{mime}={};", handlers.join(";")));
        let mut lines: Vec<&str> = text.lines().collect();
        match (find(text, mime), &line) {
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

        fn with_horreo(text: &str, on: bool) -> String {
            with_handler(text, FOLDER, DESKTOP_FILE, on)
        }

        fn folders(text: &str) -> Vec<String> {
            handlers(text, FOLDER)
        }

        const BEFORE: &str = "[Added Associations]\ninode/directory=code.desktop;\n\n\
                              [Default Applications]\ntext/plain=ted.desktop\n\
                              inode/directory=org.kde.dolphin.desktop\n";

        #[test]
        fn the_previous_choice_comes_back() {
            let on = with_horreo(BEFORE, true);
            assert_eq!(folders(&on), [DESKTOP_FILE, "org.kde.dolphin.desktop"]);
            assert_eq!(with_horreo(&on, true), on, "twice is the same");
            let off = with_horreo(&on, false);
            assert_eq!(folders(&off), ["org.kde.dolphin.desktop"]);
            assert!(off.contains("text/plain=ted.desktop"));
            assert!(off.contains("[Added Associations]\ninode/directory=code.desktop;"));
        }

        #[test]
        fn a_type_changes_alone() {
            let text = with_handler(BEFORE, "text/plain", "kate.desktop", true);
            assert_eq!(
                handlers(&text, "text/plain"),
                ["kate.desktop", "ted.desktop"]
            );
            assert_eq!(folders(&text), folders(BEFORE));
        }

        #[test]
        fn a_missing_file_or_section_is_created_and_then_left_empty() {
            let on = with_horreo("", true);
            assert_eq!(
                on,
                format!("[Default Applications]\ninode/directory={DESKTOP_FILE};\n")
            );
            assert_eq!(with_horreo(&on, false), "[Default Applications]\n");
            let on = with_horreo("[Default Applications]\na/b=c\n", true);
            assert_eq!(folders(&on), [DESKTOP_FILE]);
            assert!(on.ends_with("a/b=c\n"));
        }
    }
}
