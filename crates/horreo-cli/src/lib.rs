//! The command line of Hórreo: the commands that run in the terminal and exit instead of opening
//! the window. No `gpui`, so everything is unit tested without a window.
//!
//! [`start`] reads every argument: `-h`/`--help`, `-V`/`--version`, `--file-manager=...` and
//! `--shortcut-listener` run and exit, `--portal` answers the other programs, an unknown option is a usage error, and everything else is something to open (after
//! `--`, even what starts with a dash).

pub mod file_manager;
pub mod info;
pub mod listener;
#[cfg(target_os = "linux")]
pub mod portal;

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;
use std::sync::LazyLock;

use horreo_core::choose::Question;
use horreo_desktop::folders::FROM_WINDOWS;
use telaio_app::AppIdentity;

pub use file_manager::FileManager;
pub use info::Info;
pub use listener::Listener;

/// Who Hórreo is, for every piece of `telaio-app`: the name, the lowercase name of folders and
/// files, the application id (the same as `codes.tanis.horreo.desktop` and the shortcut of the
/// Windows installer), the version, the environment variable prefix and the repository.
pub const IDENTITY: AppIdentity = AppIdentity {
    name: "Hórreo",
    slug: "horreo",
    app_id: "codes.tanis.horreo",
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "HORREO",
    repository: "https://github.com/tanisperez/horreo",
};

/// The short git commit this build was made from, captured by `build.rs` (or taken from the
/// `HORREO_COMMIT` environment variable at build time). `None` outside a repository.
pub const COMMIT: Option<&str> = option_env!("HORREO_COMMIT");

/// The suffix of the versions between two releases, whose builds show their commit.
const DEV_SUFFIX: &str = "-dev";

/// The version as shown to people: `0.4.0-dev (4e74e2d)` for a development build with a known
/// commit, the bare version otherwise. The updater uses the bare version.
pub fn format_version_label(version: &str, commit: Option<&str>) -> String {
    match commit {
        Some(commit) if version.ends_with(DEV_SUFFIX) => format!("{version} ({commit})"),
        _ => version.to_string(),
    }
}

/// [`format_version_label`] of this build.
pub fn version_label() -> &'static str {
    static LABEL: LazyLock<&'static str> = LazyLock::new(|| {
        let label = format_version_label(IDENTITY.version, COMMIT);
        // `AppIdentity` wants a `&'static str`: leaked once, for the life of the process.
        Box::leak(label.into_boxed_str())
    });
    *LABEL
}

/// [`IDENTITY`] with the version label, for what only displays the version.
pub fn display_identity() -> AppIdentity {
    AppIdentity {
        version: version_label(),
        ..IDENTITY
    }
}

/// A command that runs without opening the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `-h`/`--help` and `-V`/`--version`.
    Info(Info),
    /// `--file-manager=on|off|status`.
    FileManager(FileManager),
    /// `--shortcut-listener` and `--shortcut-listener=stop`, not in the help: Hórreo and the
    /// Windows installer run them.
    Listener(Listener),
    /// `--portal`, which D-Bus runs.
    #[cfg(target_os = "linux")]
    Portal,
    /// An option Hórreo does not know: a usage error.
    Unknown(String),
}

impl Command {
    /// The command asked by one argument, or `None` when it is something to open.
    pub fn parse(arg: &str) -> Option<Self> {
        if let Some(info) = Info::parse(arg) {
            return Some(Command::Info(info));
        }
        if let Some(file_manager) = FileManager::parse(arg) {
            return Some(Command::FileManager(file_manager));
        }
        if let Some(listener) = Listener::parse(arg) {
            return Some(Command::Listener(listener));
        }
        #[cfg(target_os = "linux")]
        if arg == horreo_desktop::portal::SERVICE {
            return Some(Command::Portal);
        }
        // A lone `-` is a file name, as for most tools.
        (arg.starts_with('-') && arg != "-").then(|| Command::Unknown(arg.to_string()))
    }

    /// Runs the command and returns the process exit code.
    pub fn run(self) -> ExitCode {
        let code = match self {
            Command::Info(info) => info.run(),
            Command::FileManager(file_manager) => file_manager.run(),
            Command::Listener(listener) => listener.run(),
            #[cfg(target_os = "linux")]
            Command::Portal => portal::run(),
            Command::Unknown(option) => {
                let _ = std::io::stderr().write_all(unknown_option(&option).as_bytes());
                telaio_app::cli::EXIT_USAGE
            }
        };
        ExitCode::from(code)
    }
}

/// The message of an unknown option, on stderr.
fn unknown_option(option: &str) -> String {
    format!("error: unknown option '{option}'\nRun 'horreo --help' to see the options.\n")
}

/// What the app opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Opening {
    /// Paths or addresses, in order (none for the home folder).
    pub targets: Vec<OsString>,
    /// Windows opens the folder for another application, which may then ask to select a file.
    pub from_windows: bool,
    /// Another program waits for the files that are chosen.
    pub question: Option<Question>,
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Print something and exit.
    Command(Command),
    /// Open the window.
    Open(Opening),
    /// Open it to choose files for another program.
    #[cfg(target_os = "linux")]
    Choose,
}

/// Reads the arguments (without the program name). The first command found wins; `--` ends the
/// options, so `horreo -- -photos` opens a folder named `-photos`.
pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Launch {
    let mut opening = Opening::default();
    let mut options = true;
    for arg in args {
        if options {
            if arg == "--" {
                options = false;
                continue;
            }
            if cfg!(windows) && arg == FROM_WINDOWS {
                // What follows is a path, whatever it starts with.
                opening.from_windows = true;
                options = false;
                continue;
            }
            #[cfg(target_os = "linux")]
            if arg == horreo_desktop::portal::WINDOW {
                return Launch::Choose;
            }
            if let Some(command) = arg.to_str().and_then(Command::parse) {
                return Launch::Command(command);
            }
        }
        opening.targets.push(arg);
    }
    Launch::Open(opening)
}

/// Handles the command line before anything else is set up: runs a command and returns its exit
/// code as the error, or returns what the app opens.
pub fn start(args: impl IntoIterator<Item = OsString>) -> Result<Opening, ExitCode> {
    match parse_args(args) {
        Launch::Open(opening) => Ok(opening),
        #[cfg(target_os = "linux")]
        Launch::Choose => portal::window(),
        Launch::Command(command) => Err(command.run()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn open(list: &[&str]) -> Launch {
        Launch::Open(Opening {
            targets: args(list),
            ..Opening::default()
        })
    }

    #[test]
    fn only_a_development_build_shows_its_commit() {
        let label = |version| format_version_label(version, Some("4e74e2d"));
        assert_eq!(label("0.4.0-dev"), "0.4.0-dev (4e74e2d)");
        assert_eq!(label("0.4.0"), "0.4.0");
        assert_eq!(format_version_label("0.4.0-dev", None), "0.4.0-dev");
        assert!(version_label().starts_with(IDENTITY.version));
    }

    #[test]
    fn paths_in_order_and_commands_anywhere() {
        assert_eq!(parse_args(args(&[])), open(&[]));
        assert_eq!(
            parse_args(args(&[".", "smb://nas/photos", "-"])),
            open(&[".", "smb://nas/photos", "-"])
        );
        assert_eq!(
            parse_args(args(&["/tmp", "--version"])),
            Launch::Command(Command::Info(Info::Version))
        );
    }

    #[test]
    fn unknown_options_are_errors_unless_after_the_separator() {
        assert_eq!(
            parse_args(args(&["--foo"])),
            Launch::Command(Command::Unknown("--foo".to_string()))
        );
        assert_eq!(
            parse_args(args(&["--file-manager=maybe"])),
            Launch::Command(Command::Unknown("--file-manager=maybe".to_string()))
        );
        assert_eq!(
            parse_args(args(&["--", "--foo", "-h"])),
            open(&["--foo", "-h"])
        );
        #[cfg(windows)]
        assert_eq!(
            parse_args(args(&[FROM_WINDOWS, r"C:\."])),
            Launch::Open(Opening {
                targets: args(&[r"C:\."]),
                from_windows: true,
                ..Opening::default()
            })
        );
        assert!(unknown_option("--foo").contains("horreo --help"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn it_chooses_files_for_the_others() {
        assert_eq!(
            parse_args(args(&["--portal"])),
            Launch::Command(Command::Portal)
        );
        assert_eq!(parse_args(args(&["--choose"])), Launch::Choose);
        assert_eq!(parse_args(args(&["--", "--choose"])), open(&["--choose"]));
    }
}
