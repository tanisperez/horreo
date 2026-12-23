//! Opening files with other applications, and which one opens each type.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// An application that opens a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Application {
    pub name: String,
    /// Its desktop entry.
    pub entry: PathBuf,
}

/// Opens a file or a folder with the application of the system for it.
pub fn default(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let mut command = Command::new("xdg-open");
    #[cfg(windows)]
    let mut command = {
        // Explorer opens a path as a double click would, and gets it as one argument, with no
        // shell to give a meaning to `&` or `%`.
        Command::new("explorer")
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    let mut command = Command::new("open");
    command.arg(path);
    if let Some(folder) = path.parent() {
        command.current_dir(folder);
    }
    start(command)
}

/// The dialog of Windows to choose an application, for once or for every file of the type. It is
/// asked for as the Explorer does: the one of `rundll32` only offers to open it once.
#[cfg(windows)]
pub fn choose(path: &Path) -> io::Result<()> {
    use winsafe::{self as w, co};

    let failed = |error: &dyn std::fmt::Display| io::Error::other(error.to_string());
    let _com = w::CoInitializeEx(co::COINIT::APARTMENTTHREADED).map_err(|error| failed(&error))?;
    w::ShellExecuteEx(&w::SHELLEXECUTEINFO {
        // The verb belongs to the menu of the file, and this thread may end right after.
        mask: co::SEE_MASK::INVOKEIDLIST | co::SEE_MASK::NOASYNC,
        verb: Some("openas"),
        file: &path.to_string_lossy(),
        show: co::SW::SHOWNORMAL,
        ..Default::default()
    })
    .map_err(|error| failed(&error))
}

/// Opens a file with `application`.
#[cfg(target_os = "linux")]
pub fn with(application: &Application, path: &Path) -> io::Result<()> {
    let mut command = Command::new("gio");
    command.arg("launch").arg(&application.entry).arg(path);
    start(command)
}

/// Starts a program that lives on its own.
pub(crate) fn start(mut command: Command) -> io::Result<()> {
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    reap(child);
    Ok(())
}

/// Waits for it in its own thread: a finished child nobody waits for stays as a zombie.
fn reap(mut child: Child) {
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(target_os = "linux")]
pub use applications::{all, for_file, set_default};

#[cfg(target_os = "linux")]
mod applications {
    use std::collections::HashSet;
    use std::fs;

    use super::*;
    use crate::{DesktopError, entry, folders};

    /// The applications that say they open a file like `path`, the default one first. It asks
    /// the system for the type of the file, so it goes in the background.
    pub fn for_file(path: &Path, languages: &[String]) -> Vec<Application> {
        let Some(mime) = mime_of(path) else {
            return Vec::new();
        };
        let default = Command::new("xdg-mime")
            .args(["query", "default", &mime])
            .stderr(Stdio::null())
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .ok()
            .filter(|entry| !entry.is_empty());
        let mut seen = HashSet::new();
        let mut names = HashSet::new();
        default
            .into_iter()
            .chain(entry::data_folders().iter().flat_map(|folder| {
                let cache = folder.join("applications/mimeinfo.cache");
                declared(&fs::read_to_string(cache).unwrap_or_default(), &mime)
            }))
            .filter(|entry| entry != crate::DESKTOP_FILE && seen.insert(entry.clone()))
            .filter_map(|id| entry::find(&id, languages))
            .map(application)
            // Some applications install the same thing under two ids, as Google Chrome does.
            .filter(|application| names.insert(application.name.clone()))
            .collect()
    }

    /// Every application of the menus, for a file that none of the usual ones should open.
    pub fn all(languages: &[String]) -> Vec<Application> {
        let mut names = HashSet::new();
        entry::installed(languages)
            .into_iter()
            .filter(|entry| entry.shown && entry.id != crate::DESKTOP_FILE)
            .map(application)
            .filter(|application| names.insert(application.name.clone()))
            .collect()
    }

    /// Makes `application` open every file of the type of `path`.
    pub fn set_default(application: &Application, path: &Path) -> Result<(), DesktopError> {
        let mime = mime_of(path).ok_or(DesktopError::Unsupported)?;
        let id = application.entry.file_name().and_then(|name| name.to_str());
        folders::set_handler(&mime, id.ok_or(DesktopError::Unsupported)?)
    }

    fn application(entry: entry::DesktopEntry) -> Application {
        Application {
            name: entry.name,
            entry: entry.path,
        }
    }

    fn mime_of(path: &Path) -> Option<String> {
        let output = Command::new("xdg-mime")
            .args(["query", "filetype"])
            .arg(path)
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let mime = String::from_utf8_lossy(&output.stdout);
        let mime = mime.trim().split(';').next()?.trim();
        mime.contains('/').then(|| mime.to_string())
    }

    /// The desktop entries of `mime` in a `mimeinfo.cache`.
    fn declared(cache: &str, mime: &str) -> Vec<String> {
        cache
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(key, _)| *key == mime)
            .flat_map(|(_, entries)| entries.split(';'))
            .filter(|entry| !entry.is_empty())
            .map(str::to_string)
            .collect()
    }

    #[cfg(test)]
    mod tests {
        use pretty_assertions::assert_eq;

        use super::*;

        #[test]
        fn the_cache_lists_who_opens_a_type() {
            let cache =
                "[MIME Cache]\ntext/plain=ted.desktop;kate.desktop;\nimage/png=a.desktop;\n";
            assert_eq!(
                declared(cache, "text/plain"),
                ["ted.desktop", "kate.desktop"]
            );
            assert!(declared(cache, "text").is_empty());
        }
    }
}

#[cfg(windows)]
pub use associations::current;

#[cfg(windows)]
mod associations {
    use std::path::Path;

    use winreg::RegKey;
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
    use winsafe::{self as w, co, prelude::*};

    const CHOICES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";

    /// The name of the application that opens files like `path`, `None` when there is none or
    /// Windows does not say.
    pub fn current(path: &Path) -> Option<String> {
        let extension = path.extension()?.to_str()?;
        let id = class(extension)?;
        let classes = RegKey::predef(HKEY_CLASSES_ROOT);
        // The ones of the Store have no program with a name.
        let packaged = classes
            .open_subkey(format!(r"{id}\Application"))
            .and_then(|key| key.get_value::<String, _>("AppUserModelID"))
            .ok()
            .and_then(|application| packaged_name(&application));
        packaged.or_else(|| {
            let command: String = classes
                .open_subkey(format!(r"{id}\shell\open\command"))
                .and_then(|key| key.get_value(""))
                .ok()?;
            program_name(program(&command)?)
        })
    }

    /// The class of the files with `extension`: the one the user chose, or the one of the system.
    fn class(extension: &str) -> Option<String> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let choice = |key: &str| {
            user.open_subkey(format!(r"{CHOICES}\.{extension}\{key}"))
                .and_then(|key| key.get_value::<String, _>("ProgId"))
                .ok()
        };
        // Newer versions of Windows 11 write the first one.
        choice(r"UserChoiceLatest\ProgId")
            .or_else(|| choice("UserChoice"))
            .or_else(|| {
                RegKey::predef(HKEY_CLASSES_ROOT)
                    .open_subkey(format!(".{extension}"))
                    .and_then(|key| key.get_value(""))
                    .ok()
            })
            .filter(|class| !class.is_empty())
    }

    fn packaged_name(application: &str) -> Option<String> {
        let _com = w::CoInitializeEx(co::COINIT::APARTMENTTHREADED).ok()?;
        let item = w::SHCreateItemFromParsingName::<w::IShellItem>(
            &format!(r"shell:AppsFolder\{application}"),
            None::<&w::IBindCtx>,
        )
        .ok()?;
        item.GetDisplayName(co::SIGDN::NORMALDISPLAY).ok()
    }

    /// The description of a program, which is the name Windows shows, or its file name.
    fn program_name(program: &str) -> Option<String> {
        let described = w::HVERSIONINFO::GetFileVersionInfo(program)
            .ok()
            .and_then(|info| {
                let language = *info.langs_and_cps().ok()?.first()?;
                info.str_val(language, "FileDescription").ok()
            })
            .filter(|name| !name.trim().is_empty());
        described.or_else(|| Some(Path::new(program).file_stem()?.to_str()?.to_string()))
    }

    /// The program of a command: what is quoted, or what goes up to `.exe`.
    fn program(command: &str) -> Option<&str> {
        match command.trim_start().strip_prefix('"') {
            Some(rest) => rest.split('"').next(),
            None => {
                let end = command.to_ascii_lowercase().find(".exe")? + ".exe".len();
                command.get(..end).map(str::trim_start)
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_program_of_a_command() {
            assert_eq!(
                program(r#""C:\My app\a.exe" --open "%1""#),
                Some(r"C:\My app\a.exe")
            );
            assert_eq!(
                program(r"C:\Windows\notepad.exe %1"),
                Some(r"C:\Windows\notepad.exe")
            );
            assert_eq!(program("nothing"), None);
        }
    }
}
