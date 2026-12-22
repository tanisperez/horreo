//! Opening files with other applications, and a terminal in a folder.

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

/// The dialog of Windows to choose an application.
#[cfg(windows)]
pub fn choose(path: &Path) -> io::Result<()> {
    let mut command = Command::new("rundll32");
    command.arg("shell32.dll,OpenAs_RunDLL").arg(path);
    start(command)
}

/// Opens a file with `application`.
#[cfg(target_os = "linux")]
pub fn with(application: &Application, path: &Path) -> io::Result<()> {
    let mut command = Command::new("gio");
    command.arg("launch").arg(&application.entry).arg(path);
    start(command)
}

/// Opens a terminal in `folder`.
pub fn terminal(folder: &Path) -> io::Result<()> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for (program, arguments) in terminals() {
        let mut command = Command::new(&program);
        command.args(arguments).current_dir(folder);
        if program == "wt" {
            command.arg("-d").arg(folder);
        }
        match start(command) {
            Ok(()) => return Ok(()),
            Err(error) => last = error,
        }
    }
    Err(last)
}

#[cfg(windows)]
fn terminals() -> Vec<(String, Vec<&'static str>)> {
    vec![
        ("wt".into(), vec![]),
        ("cmd".into(), vec!["/c", "start", "powershell"]),
    ]
}

/// The user's choice, the standard launcher and then the terminals of the desktops, which start
/// in the current folder.
#[cfg(not(windows))]
fn terminals() -> Vec<(String, Vec<&'static str>)> {
    let own = std::env::var("TERMINAL")
        .ok()
        .filter(|terminal| !terminal.is_empty());
    let mut known = vec![
        "konsole",
        "ptyxis",
        "gnome-terminal",
        "xfce4-terminal",
        "ghostty",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "xterm",
    ];
    // Each desktop its own first.
    if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("GNOME")) {
        known.rotate_left(1);
    }
    own.into_iter()
        .chain(["xdg-terminal-exec".to_string()])
        .chain(known.into_iter().map(str::to_string))
        .map(|program| (program, Vec::new()))
        .collect()
}

/// Starts a program that lives on its own.
fn start(mut command: Command) -> io::Result<()> {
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
pub(crate) fn data_folders() -> Vec<PathBuf> {
    let system = std::env::var_os("XDG_DATA_DIRS").unwrap_or_default();
    dirs::data_dir()
        .into_iter()
        .chain(std::env::split_paths(&system))
        .chain(["/usr/local/share".into(), "/usr/share".into()])
        .filter(|path| path.is_absolute())
        .collect()
}

#[cfg(target_os = "linux")]
pub use applications::for_file;

#[cfg(target_os = "linux")]
mod applications {
    use std::collections::HashSet;
    use std::fs;

    use super::*;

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
        let folders = data_folders();
        let mut seen = HashSet::new();
        let mut names = HashSet::new();
        default
            .into_iter()
            .chain(folders.iter().flat_map(|folder| {
                let cache = folder.join("applications/mimeinfo.cache");
                declared(&fs::read_to_string(cache).unwrap_or_default(), &mime)
            }))
            .filter(|entry| entry != crate::DESKTOP_FILE && seen.insert(entry.clone()))
            .filter_map(|entry| {
                let path = folders
                    .iter()
                    .map(|folder| folder.join("applications").join(&entry))
                    .find(|path| path.exists())?;
                let name = name(&fs::read_to_string(&path).ok()?, languages)?;
                Some(Application { name, entry: path })
            })
            // Some applications install the same thing under two ids, as Google Chrome does.
            .filter(|application| names.insert(application.name.clone()))
            .collect()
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

    /// The name of a desktop entry in the first of `languages` (`gl-ES`, `es`) it has, `None`
    /// for one that is hidden from menus by being uninstalled.
    fn name(entry: &str, languages: &[String]) -> Option<String> {
        let main: Vec<(&str, &str)> = entry
            .lines()
            .skip_while(|line| line.trim() != "[Desktop Entry]")
            .skip(1)
            .take_while(|line| !line.starts_with('['))
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.trim(), value.trim()))
            .collect();
        let value = |key: &str| {
            main.iter()
                .find(|(found, _)| *found == key)
                .map(|(_, value)| value.to_string())
        };
        if value("Hidden").as_deref() == Some("true") {
            return None;
        }
        languages
            .iter()
            .filter_map(|language| language.split(['-', '_']).next())
            .find_map(|language| value(&format!("Name[{language}]")))
            .or_else(|| value("Name"))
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
        fn the_name_is_the_one_of_the_language() {
            let entry = "[Desktop Entry]\nName=Files\nName[es]=Archivos\n\
                         [Desktop Action new]\nName=New window\n";
            let name = |language: &str| name(entry, &[language.to_string()]);
            assert_eq!(name("es-ES").as_deref(), Some("Archivos"));
            assert_eq!(name("gl").as_deref(), Some("Files"));
            assert_eq!(
                super::name("[Desktop Entry]\nName=x\nHidden=true", &[]),
                None
            );
        }
    }
}
