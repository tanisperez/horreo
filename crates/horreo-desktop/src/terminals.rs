//! The terminals of this computer, and opening one in a folder.

use std::io;
use std::path::Path;
use std::process::Command;

use crate::open::start;

/// An installed terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    /// What the settings keep: the desktop entry on Linux, a short name on Windows.
    pub id: String,
    pub name: String,
    command: Vec<String>,
}

/// The installed terminals, by name, and which of them the system would open. It reads the disk
/// and asks the desktop, so it goes in the background.
pub fn installed(languages: &[String]) -> (Vec<Terminal>, Option<String>) {
    let terminals = system::installed(languages);
    let automatic = system::automatic(&terminals);
    (terminals, automatic)
}

/// Opens a terminal in `folder`: the one with the id `chosen`, or the one of the system when it is
/// empty or no longer installed.
pub fn open(folder: &Path, chosen: &str) -> io::Result<()> {
    if !chosen.is_empty() {
        match system::installed(&[])
            .into_iter()
            .find(|terminal| terminal.id == chosen)
        {
            Some(terminal) => return run(&terminal.command, folder),
            None => log::warn!("the terminal {chosen} is not installed"),
        }
    }
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for command in system::candidates() {
        match run(&command, folder) {
            Ok(()) => return Ok(()),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Starts it in `folder`, where a terminal opens its shell.
fn run(command: &[String], folder: &Path) -> io::Result<()> {
    let Some((program, arguments)) = command.split_first() else {
        return Err(io::ErrorKind::NotFound.into());
    };
    let mut command = Command::new(program);
    command.args(arguments).current_dir(folder);
    // It starts in the home folder unless it is told another one.
    if Path::new(program)
        .file_stem()
        .is_some_and(|name| name == "tterm")
    {
        command.arg(folder);
    }
    #[cfg(windows)]
    system::adjust(&mut command, program, folder);
    start(command)
}

#[cfg(not(windows))]
mod system {
    use super::Terminal;

    /// The terminals of the desktops, tterm and the usual ones, which start in the current folder.
    const KNOWN: [&str; 11] = [
        "konsole",
        "ptyxis",
        "gnome-terminal",
        "xfce4-terminal",
        TTERM,
        "ghostty",
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "xterm",
    ];
    const TTERM: &str = "tterm";
    /// The launcher that follows the choice of the desktop.
    #[cfg(target_os = "linux")]
    const LAUNCHER: &str = "xdg-terminal-exec";

    #[cfg(not(target_os = "linux"))]
    pub fn installed(_: &[String]) -> Vec<Terminal> {
        Vec::new()
    }

    #[cfg(not(target_os = "linux"))]
    pub fn automatic(_: &[Terminal]) -> Option<String> {
        None
    }

    #[cfg(not(target_os = "linux"))]
    pub fn candidates() -> Vec<Vec<String>> {
        KNOWN.iter().map(|name| vec![name.to_string()]).collect()
    }

    #[cfg(target_os = "linux")]
    pub use linux::{automatic, candidates, installed};

    #[cfg(target_os = "linux")]
    mod linux {
        use std::path::Path;
        use std::process::{Command, Stdio};

        use super::{KNOWN, LAUNCHER, TTERM, Terminal};
        use crate::entry;

        /// Its script installs it in `~/.local/bin`, which the session may not have in the `PATH`.
        const TTERM_ENTRY: &str = "codes.tanis.tterm.desktop";

        pub fn installed(languages: &[String]) -> Vec<Terminal> {
            entry::installed(languages)
                .into_iter()
                .filter(|entry| entry.shown && entry.terminal_emulator)
                .map(|entry| Terminal {
                    id: entry.id,
                    name: entry.name,
                    command: own_window(entry.command),
                })
                .filter(|terminal| !terminal.command.is_empty())
                .collect()
        }

        /// Without the option that hands the window to a running process, which would open it in
        /// the folder of that one.
        fn own_window(mut command: Vec<String>) -> Vec<String> {
            command.retain(|word| !word.starts_with("--gtk-single-instance"));
            command
        }

        /// The user's choice, the one of KDE, the standard launcher, the known terminals and any
        /// other installed one.
        pub fn candidates() -> Vec<Vec<String>> {
            let one = |program: String| vec![program];
            let tterm = entry::find(TTERM_ENTRY, &[]).map(|entry| entry.command);
            variable()
                .map(one)
                .into_iter()
                .chain(kde())
                .chain([one(LAUNCHER.to_string())])
                .chain(known(is_desktop("GNOME"), tterm))
                .chain(installed(&[]).into_iter().map(|terminal| terminal.command))
                .collect()
        }

        /// The known terminals, the ones of the desktop first. `tterm` is the command of its
        /// desktop entry.
        fn known(gnome: bool, tterm: Option<Vec<String>>) -> Vec<Vec<String>> {
            let mut names = KNOWN.to_vec();
            if gnome {
                names.rotate_left(1);
            }
            names
                .into_iter()
                .map(|name| match &tterm {
                    Some(command) if name == TTERM => command.clone(),
                    _ => vec![name.to_string()],
                })
                .collect()
        }

        /// The name of the first candidate that is installed.
        pub fn automatic(terminals: &[Terminal]) -> Option<String> {
            let command = candidates()
                .into_iter()
                .find(|command| command.first().is_some_and(|program| exists(program)))?;
            let program = command.first()?;
            if program == LAUNCHER {
                let id = output(Command::new(LAUNCHER).arg("--print-id"))?;
                // It may add the action after the id.
                let id = id.split(':').next()?;
                return terminals
                    .iter()
                    .find(|terminal| terminal.id == id)
                    .map(|terminal| terminal.name.clone());
            }
            let found = terminals.iter().find(|terminal| {
                terminal.command.first().is_some_and(|other| {
                    Path::new(other).file_name() == Path::new(program).file_name()
                })
            });
            Some(found.map_or_else(|| program.clone(), |terminal| terminal.name.clone()))
        }

        fn variable() -> Option<String> {
            std::env::var("TERMINAL")
                .ok()
                .filter(|terminal| !terminal.is_empty())
        }

        fn is_desktop(name: &str) -> bool {
            std::env::var("XDG_CURRENT_DESKTOP")
                .is_ok_and(|desktop| desktop.split(':').any(|part| part == name))
        }

        /// The terminal chosen in the settings of KDE, which keeps nothing for Konsole.
        fn kde() -> Option<Vec<String>> {
            if !is_desktop("KDE") {
                return None;
            }
            let read = |key: &str| {
                output(Command::new("kreadconfig6").args(["--group", "General", "--key", key]))
            };
            if let Some(entry) = read("TerminalService").and_then(|id| entry::find(&id, &[])) {
                return Some(own_window(entry.command));
            }
            let words = read("TerminalApplication")?;
            Some(words.split_whitespace().map(str::to_string).collect())
        }

        fn output(command: &mut Command) -> Option<String> {
            let output = command.stderr(Stdio::null()).output().ok()?;
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            (output.status.success() && !text.is_empty()).then_some(text)
        }

        fn exists(program: &str) -> bool {
            if program.contains('/') {
                return Path::new(program).exists();
            }
            std::env::var_os("PATH").is_some_and(|path| {
                std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
            })
        }

        #[cfg(test)]
        mod tests {
            use pretty_assertions::assert_eq;

            use super::*;

            #[test]
            fn tterm_goes_after_the_ones_of_the_desktops_and_before_the_others() {
                let path = vec!["/home/ana/.local/bin/tterm".to_string()];
                for gnome in [false, true] {
                    let known = known(gnome, Some(path.clone()));
                    let at = |command: &[String]| known.iter().position(|one| one == command);
                    let tterm = at(&path);
                    assert!(tterm > at(&["gnome-terminal".to_string()]));
                    assert!(tterm < at(&["kitty".to_string()]));
                }
                assert!(known(false, None).contains(&vec!["tterm".to_string()]));
            }

            #[test]
            fn a_window_is_not_handed_to_another_process() {
                let command = ["/usr/bin/ghostty", "--gtk-single-instance=true"];
                assert_eq!(
                    own_window(command.map(str::to_string).to_vec()),
                    ["/usr/bin/ghostty"]
                );
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use std::os::windows::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::Terminal;

    /// `CREATE_NO_WINDOW`: `cmd` only starts the shell, which opens its own window.
    const NO_WINDOW: u32 = 0x0800_0000;

    /// The terminals Hórreo knows: id, name, program and the folder where its installer leaves it,
    /// as a variable and what follows, since not all of them are in the `PATH`.
    const KNOWN: [(&str, &str, &str, (&str, &str)); 4] = [
        (
            "wt",
            "Windows Terminal",
            "wt.exe",
            ("LOCALAPPDATA", r"Microsoft\WindowsApps"),
        ),
        (
            "tterm",
            "Tanis Terminal",
            "tterm.exe",
            ("LOCALAPPDATA", r"Programs\tterm"),
        ),
        (
            "alacritty",
            "Alacritty",
            "alacritty.exe",
            ("ProgramFiles", "Alacritty"),
        ),
        (
            "wezterm",
            "WezTerm",
            "wezterm-gui.exe",
            ("ProgramFiles", "WezTerm"),
        ),
    ];
    /// The shells, which open in the console of Windows.
    const SHELLS: [(&str, &str, &str); 3] = [
        ("pwsh", "PowerShell 7", "pwsh.exe"),
        ("powershell", "Windows PowerShell", "powershell.exe"),
        ("cmd", "Command Prompt", "cmd.exe"),
    ];

    pub fn installed(_: &[String]) -> Vec<Terminal> {
        let known = KNOWN.iter().filter_map(|(id, name, program, place)| {
            let path = find(program, Some(place))?;
            Some(Terminal {
                id: id.to_string(),
                name: name.to_string(),
                command: vec![path.to_string_lossy().into_owned()],
            })
        });
        let shells = SHELLS.iter().filter_map(|(id, name, program)| {
            find(program, None)?;
            Some(Terminal {
                id: id.to_string(),
                name: name.to_string(),
                // The empty text is the title of the window.
                command: ["cmd", "/c", "start", "", program]
                    .map(str::to_string)
                    .to_vec(),
            })
        });
        known.chain(shells).collect()
    }

    pub fn candidates() -> Vec<Vec<String>> {
        let mut terminals = installed(&[]);
        // Windows Terminal, and without it the shell every Windows has.
        terminals.retain(|terminal| matches!(terminal.id.as_str(), "wt" | "powershell"));
        terminals
            .into_iter()
            .map(|terminal| terminal.command)
            .collect()
    }

    pub fn automatic(terminals: &[Terminal]) -> Option<String> {
        ["wt", "powershell"].iter().find_map(|id| {
            terminals
                .iter()
                .find(|terminal| terminal.id == *id)
                .map(|terminal| terminal.name.clone())
        })
    }

    pub fn adjust(command: &mut Command, program: &str, folder: &Path) {
        match Path::new(program)
            .file_stem()
            .and_then(|name| name.to_str())
        {
            // It opens the folder of its profile otherwise.
            Some("wt") => {
                command.arg("-d").arg(folder);
            }
            Some("cmd") => {
                command.creation_flags(NO_WINDOW);
            }
            _ => {}
        }
    }

    fn find(program: &str, place: Option<&(&str, &str)>) -> Option<PathBuf> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .chain(place.and_then(|(variable, folder)| {
                Some(PathBuf::from(std::env::var_os(variable)?).join(folder))
            }))
            .map(|folder| folder.join(program))
            // The one of the Store is a link that only `symlink_metadata` reads.
            .find(|path| path.symlink_metadata().is_ok())
    }
}
