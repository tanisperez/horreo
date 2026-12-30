//! Fardo, the archive manager of the same family: extracting and compressing from the menu of the
//! files. Hórreo only starts it. The progress, the password and the questions are in its window.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::open::start;

#[cfg(windows)]
const PROGRAM: &str = "fardo.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "fardo";

/// The ends of the names of the archives Fardo opens. The ones of a `tar` end like the file that
/// is only compressed, except the short ones.
const ARCHIVES: [&str; 19] = [
    "zip", "7z", "tar", "gz", "tgz", "xz", "txz", "zst", "tzst", "bz2", "tbz", "tbz2", "rar",
    "iso", "cab", "deb", "rpm", "zip.001", "7z.001",
];

/// The formats of the menu, as `--as` takes them.
pub const FORMATS: [&str; 3] = ["zip", "7z", "tar.zst"];

/// What Fardo is asked to do with the selected files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task {
    /// Extract each archive where it is.
    ExtractHere,
    /// Extract the archives in a folder.
    ExtractTo(PathBuf),
    /// Make an archive at once, in one of [`FORMATS`].
    CompressAs(&'static str),
    /// Open the window of a new archive, to choose how it is made.
    Compress,
}

/// Where Fardo is, when it is installed. It reads the disk, so it goes in the background.
pub fn find() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_in(std::env::split_paths(&path).chain(own_folder()))
}

/// Where its installer puts it, which may not be on the `PATH`.
fn own_folder() -> Option<PathBuf> {
    #[cfg(windows)]
    return Some(dirs::data_local_dir()?.join("Programs").join("Fardo"));
    #[cfg(not(windows))]
    return Some(dirs::home_dir()?.join(".local/bin"));
}

fn find_in(folders: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    folders
        .into_iter()
        // A relative folder of the `PATH` would be one of the files shown.
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(PROGRAM))
        .find(|path| path.is_file())
}

/// Whether the name is the one of an archive Fardo opens. Of one in parts, only the first.
pub fn is_archive(name: &str) -> bool {
    let name = name.to_lowercase();
    ARCHIVES.iter().any(|end| {
        name.strip_suffix(end)
            .and_then(|start| start.strip_suffix('.'))
            .is_some_and(|start| !start.is_empty())
    })
}

/// Starts Fardo with the files.
pub fn run(program: &Path, task: &Task, paths: &[PathBuf]) -> io::Result<()> {
    let mut command = Command::new(program);
    command.args(arguments(task, paths));
    // A program of the console: without this, its black window shows for a moment.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    start(command)
}

fn arguments(task: &Task, paths: &[PathBuf]) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = match task {
        Task::ExtractHere => vec!["--extract-here".into()],
        Task::ExtractTo(folder) => vec!["--extract-to".into(), folder.into()],
        Task::CompressAs(format) => vec!["--as".into(), format.into()],
        Task::Compress => vec!["--compress".into()],
    };
    // What comes next is a path, even when it starts with a dash.
    arguments.push("--".into());
    arguments.extend(paths.iter().map(OsString::from));
    arguments
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_name_tells_an_archive() {
        for name in [
            "photos.zip",
            "PHOTOS.ZIP",
            "code.tar.gz",
            "code.tgz",
            "a.b.7z",
            "film.rar",
            "backup.zip.001",
        ] {
            assert!(is_archive(name), "{name}");
        }
        for name in [
            "zip",
            ".zip",
            "photo.jpg",
            "azip",
            "a.zip.002",
            "a.zip.txt",
            "",
        ] {
            assert!(!is_archive(name), "{name}");
        }
    }

    #[test]
    fn the_paths_go_after_the_options() {
        let paths = [PathBuf::from("/a b/-x.zip"), PathBuf::from("/c.7z")];
        let line = |task| {
            arguments(&task, &paths)
                .into_iter()
                .map(|argument| argument.into_string().unwrap_or_default())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            line(Task::ExtractHere),
            ["--extract-here", "--", "/a b/-x.zip", "/c.7z"]
        );
        assert_eq!(
            line(Task::ExtractTo("/to here".into())),
            ["--extract-to", "/to here", "--", "/a b/-x.zip", "/c.7z"]
        );
        assert_eq!(
            line(Task::CompressAs("tar.zst"))[..3],
            ["--as", "tar.zst", "--"]
        );
        assert_eq!(line(Task::Compress)[..2], ["--compress", "--"]);
    }

    #[test]
    fn it_is_found_where_it_is_and_only_in_whole_paths() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let empty = folder.path().join("empty");
        let full = folder.path().join("full");
        std::fs::create_dir_all(&empty)?;
        // A folder with its name is not the program.
        std::fs::create_dir_all(folder.path().join("odd").join(PROGRAM))?;
        std::fs::create_dir_all(&full)?;
        std::fs::write(full.join(PROGRAM), "")?;
        let folders = [
            ".".into(),
            empty.clone(),
            folder.path().join("odd"),
            full.clone(),
        ];
        assert_eq!(find_in(folders), Some(full.join(PROGRAM)));
        assert_eq!(find_in([empty]), None);
        Ok(())
    }
}
