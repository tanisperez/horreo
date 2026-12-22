//! `--file-manager=on|off|status`: Hórreo as the file manager of the desktop, for the install
//! script and for whoever prefers the terminal to Settings.

use horreo_desktop::{DesktopError, State, folders, shortcut};
use telaio_app::cli;

/// What to do with the integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileManager {
    On,
    Off,
    Status,
}

/// The shortcut as the user of this system knows it.
const SHORTCUT: &str = if cfg!(windows) { "Win+E" } else { "Meta+E" };

impl FileManager {
    /// The command asked by an argument, or `None` when it is not ours.
    pub fn parse(arg: &str) -> Option<Self> {
        match arg.strip_prefix("--file-manager=")? {
            "on" => Some(FileManager::On),
            "off" => Some(FileManager::Off),
            "status" => Some(FileManager::Status),
            _ => None,
        }
    }

    /// Runs it, prints how things are left and returns the exit code.
    pub fn run(self) -> u8 {
        let results = match self {
            FileManager::On => vec![
                (SHORTCUT, shortcut::set(true)),
                ("folders", folders::set(true)),
            ],
            FileManager::Off => {
                vec![
                    (SHORTCUT, shortcut::set(false)),
                    ("folders", folders::set(false)),
                ]
            }
            FileManager::Status => Vec::new(),
        };
        let mut code = cli::EXIT_SUCCESS;
        for (name, result) in results {
            match result {
                // Only one of the two exists on some systems, and that is fine.
                Ok(()) | Err(DesktopError::Unsupported) => {}
                Err(error) => {
                    eprintln!("error: {name}: {error}");
                    code = 1;
                }
            }
        }
        println!("{}", line(SHORTCUT, shortcut::state()));
        println!("{}", line("folders", folders::state()));
        if shortcut::waits_for_sign_in() {
            println!("{SHORTCUT} changes the next time you sign in to Windows");
        }
        code
    }
}

fn line(name: &str, state: State) -> String {
    let state = match state {
        State::On => "open Hórreo",
        State::Off => "open another file manager",
        State::Unsupported => "not supported on this desktop",
    };
    format!("{name}: {state}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_values_are_known() {
        assert_eq!(
            FileManager::parse("--file-manager=on"),
            Some(FileManager::On)
        );
        assert_eq!(
            FileManager::parse("--file-manager=status"),
            Some(FileManager::Status)
        );
        assert_eq!(FileManager::parse("--file-manager"), None);
        assert_eq!(FileManager::parse("--file-manager=yes"), None);
    }
}
