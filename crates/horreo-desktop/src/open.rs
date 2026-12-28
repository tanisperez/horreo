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
    /// The system opens with it the files it was asked for.
    pub default: bool,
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

/// Opens files with `application`, all of them at once. `gio` starts one that takes a single file
/// once for each.
#[cfg(target_os = "linux")]
pub fn with(application: &Application, paths: &[PathBuf]) -> io::Result<()> {
    launch(&application.entry, paths)
}

#[cfg(target_os = "linux")]
fn launch(entry: &Path, paths: &[PathBuf]) -> io::Result<()> {
    let mut command = Command::new("gio");
    command.arg("launch").arg(entry).args(paths);
    start(command)
}

/// Opens each file with the application of the system for it. The ones that share it go to it
/// together, so it opens one window and not one for each. It asks the system for their types, so
/// it goes in the background.
#[cfg(target_os = "linux")]
pub fn several(paths: &[PathBuf]) -> io::Result<()> {
    let (groups, mut alone) = applications::by_default(paths);
    let mut result = Ok(());
    for (entry, files) in groups {
        match launch(&entry, &files) {
            // Without `gio`, one by one.
            Err(error) if error.kind() == io::ErrorKind::NotFound => alone.extend(files),
            Err(error) => result = Err(error),
            Ok(()) => {}
        }
    }
    one_by_one(&alone).and(result)
}

/// Opens each file with the application of the system for it.
#[cfg(not(target_os = "linux"))]
pub fn several(paths: &[PathBuf]) -> io::Result<()> {
    one_by_one(paths)
}

/// Tries all of them, even when one cannot be opened.
fn one_by_one(paths: &[PathBuf]) -> io::Result<()> {
    let mut result = Ok(());
    for path in paths {
        if let Err(error) = default(path) {
            result = Err(error);
        }
    }
    result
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
pub use applications::{all, for_files, set_default};

#[cfg(target_os = "linux")]
mod applications {
    use std::collections::hash_map::Entry as Slot;
    use std::collections::{HashMap, HashSet};
    use std::ffi::OsString;
    use std::fs;

    use super::*;
    use crate::{DesktopError, entry, folders};

    const FOLDER: &str = "inode/directory";

    /// The applications that say they open all of `paths`, the default one first. The ones of a
    /// folder go by name, as Hórreo is the one that opens it. It asks the system for the types of
    /// the files, so it goes in the background.
    pub fn for_files(paths: &[PathBuf], languages: &[String]) -> Vec<Application> {
        let Some(types) = types_of(paths) else {
            return Vec::new();
        };
        let mimes: HashSet<&String> = types.values().collect();
        let folder = mimes.iter().any(|mime| *mime == FOLDER);
        let defaults: Vec<Option<String>> = mimes.iter().map(|mime| default_of(mime)).collect();
        let default = match defaults.split_first() {
            Some((Some(first), rest)) if !folder => rest
                .iter()
                .all(|other| other.as_ref() == Some(first))
                .then_some(first),
            _ => None,
        };
        let caches: Vec<String> = entry::data_folders()
            .iter()
            .filter_map(|folder| {
                fs::read_to_string(folder.join("applications/mimeinfo.cache")).ok()
            })
            .collect();
        let openers = mimes
            .iter()
            .zip(&defaults)
            .map(|(mime, default)| {
                let declared = caches.iter().flat_map(|cache| declared(cache, mime));
                default.iter().cloned().chain(declared).collect()
            })
            .collect();
        let mut names = HashSet::new();
        let mut applications: Vec<Application> = default
            .cloned()
            .into_iter()
            .chain(in_all(openers).into_iter().filter(|id| Some(id) != default))
            .filter(|id| id != crate::DESKTOP_FILE)
            .filter_map(|id| entry::find(&id, languages))
            // What only opens links says it opens folders too.
            .filter(|entry| entry.shown || !folder)
            .map(|entry| Application {
                default: Some(&entry.id) == default,
                ..application(entry)
            })
            // Some applications install the same thing under two ids, as Google Chrome does.
            .filter(|application| names.insert(application.name.clone()))
            .collect();
        if folder {
            applications.sort_by_key(|application| application.name.to_lowercase());
        }
        applications
    }

    /// The entries that are in every list, once each and in the order of the first one.
    fn in_all(mut lists: Vec<Vec<String>>) -> Vec<String> {
        if lists.is_empty() {
            return Vec::new();
        }
        let mut first = lists.remove(0);
        let mut seen = HashSet::new();
        first.retain(|id| lists.iter().all(|list| list.contains(id)) && seen.insert(id.clone()));
        first
    }

    /// The files of each default application, by its desktop entry, and the ones without one.
    pub(super) fn by_default(paths: &[PathBuf]) -> (Vec<(PathBuf, Vec<PathBuf>)>, Vec<PathBuf>) {
        let mut entries: HashMap<String, Option<PathBuf>> = HashMap::new();
        let mut types: HashMap<OsString, Option<String>> = HashMap::new();
        let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        let mut alone = Vec::new();
        for path in paths {
            let mime = types.entry(kind(path)).or_insert_with(|| mime_of(path));
            let entry = mime.as_ref().and_then(|mime| {
                let find = || Some(entry::find(&default_of(mime)?, &[])?.path);
                entries.entry(mime.clone()).or_insert_with(find).clone()
            });
            match entry {
                None => alone.push(path.clone()),
                Some(entry) => match groups.iter_mut().find(|(other, _)| *other == entry) {
                    Some((_, files)) => files.push(path.clone()),
                    None => groups.push((entry, vec![path.clone()])),
                },
            }
        }
        (groups, alone)
    }

    /// The type of each [`kind`] of file, `None` when the system does not know one of them.
    fn types_of(paths: &[PathBuf]) -> Option<HashMap<OsString, String>> {
        let mut types = HashMap::new();
        for path in paths {
            if let Slot::Vacant(slot) = types.entry(kind(path)) {
                slot.insert(mime_of(path)?);
            }
        }
        Some(types)
    }

    /// What tells two types apart without asking the system, which starts a process: a hundred
    /// photos are one question. A file without an extension is its own kind.
    fn kind(path: &Path) -> OsString {
        match path.extension() {
            Some(extension) => extension.to_ascii_lowercase(),
            None => path.into(),
        }
    }

    /// The desktop entry that opens the files of a type.
    fn default_of(mime: &str) -> Option<String> {
        let output = Command::new("xdg-mime")
            .args(["query", "default", mime])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let id = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!id.is_empty()).then_some(id)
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
            default: false,
        }
    }

    fn mime_of(path: &Path) -> Option<String> {
        if path.is_dir() {
            return Some(FOLDER.to_string());
        }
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

        #[test]
        fn several_types_have_the_applications_that_open_all_of_them() {
            let list = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
            assert_eq!(in_all(vec![list(&["b", "a", "b"])]), ["b", "a"]);
            let lists = vec![list(&["a", "b", "c"]), list(&["c", "x", "a"])];
            assert_eq!(in_all(lists), ["a", "c"]);
            assert!(in_all(Vec::new()).is_empty());
        }

        #[test]
        fn files_with_the_same_extension_are_asked_for_once() {
            assert_eq!(kind(Path::new("/x/a.JPG")), kind(Path::new("/y/b.jpg")));
            assert_ne!(kind(Path::new("/x/README")), kind(Path::new("/x/LICENSE")));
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
