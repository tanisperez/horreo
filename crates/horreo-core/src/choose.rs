//! Choosing files for another program: what it asks, what the window answers, and which files it
//! wants to see. Both travel between two processes of Hórreo.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Entry, name};

/// What is chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ask {
    /// Files that exist.
    Open { several: bool },
    /// Folders that exist.
    Folder { several: bool },
    /// Where to write a file, with the name that the program proposes.
    Save { name: String },
    /// The folder for several files, whose names are known.
    SaveAll { names: Vec<OsString> },
}

/// A type of file of the program, such as its pictures.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileType {
    pub label: String,
    /// As `*.png`. Without any, every file is of this type.
    pub patterns: Vec<String>,
}

/// Something else that the program asks, such as an encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// The id and the label of each one. Without any it is yes or no: `true` or `false`.
    pub options: Vec<(String, String)>,
    pub chosen: String,
}

/// What a program asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub ask: Ask,
    pub title: String,
    /// What the button says, when the program has a word for it.
    pub accept: Option<String>,
    /// Where to start.
    pub folder: Option<OsString>,
    pub types: Vec<FileType>,
    /// The one of `types` in use.
    pub current: usize,
    pub choices: Vec<Choice>,
}

/// What the user chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub paths: Vec<OsString>,
    /// The one of the types in use.
    pub current: usize,
    /// The id of each choice, and of what was chosen.
    pub choices: Vec<(String, String)>,
}

impl Ask {
    /// Whether the files only say what the folder has.
    pub fn is_folder(&self) -> bool {
        matches!(self, Ask::Folder { .. } | Ask::SaveAll { .. })
    }

    pub fn is_save(&self) -> bool {
        matches!(self, Ask::Save { .. } | Ask::SaveAll { .. })
    }

    pub fn several(&self) -> bool {
        matches!(
            self,
            Ask::Open { several: true } | Ask::Folder { several: true }
        )
    }
}

/// Which items a window that chooses shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    Folders,
    /// The folders and the files of a type.
    Files(FileType),
}

impl Wanted {
    pub fn accepts(&self, entry: &Entry) -> bool {
        entry.is_folder()
            || match self {
                Wanted::Folders => false,
                Wanted::Files(kind) => kind.accepts(&entry.name),
            }
    }
}

impl FileType {
    pub fn accepts(&self, name: &str) -> bool {
        self.patterns.is_empty() || self.patterns.iter().any(|one| matches(one, name))
    }
}

/// Whether a name follows a pattern with `*`, `?` and `[a-z]`, in capitals or not.
fn matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let (mut at, mut read) = (0, 0);
    // Where the last star was, and how much of the name it has taken.
    let mut star: Option<(usize, usize)> = None;
    while read < name.len() {
        if pattern.get(at) == Some(&'*') {
            star = Some((at, read));
            at += 1;
        } else if let Some(next) = one(&pattern, at, name[read]) {
            at = next;
            read += 1;
        } else if let Some((place, taken)) = star {
            star = Some((place, taken + 1));
            at = place + 1;
            read = taken + 1;
        } else {
            return false;
        }
    }
    pattern[at..].iter().all(|rest| *rest == '*')
}

/// Where the pattern goes on when its piece at `at` accepts a letter.
fn one(pattern: &[char], at: usize, letter: char) -> Option<usize> {
    match pattern.get(at)? {
        '?' => Some(at + 1),
        '[' => {
            let Some(length) = pattern[at + 1..].iter().skip(1).position(|one| *one == ']') else {
                // Not a set: the letter itself.
                return (letter == '[').then_some(at + 1);
            };
            let set = &pattern[at + 1..at + 2 + length];
            let (not, set) = match set {
                ['!' | '^', rest @ ..] if !rest.is_empty() => (true, rest),
                set => (false, set),
            };
            (in_set(set, letter) != not).then_some(at + 3 + length)
        }
        same => (*same == letter).then_some(at + 1),
    }
}

fn in_set(mut set: &[char], letter: char) -> bool {
    loop {
        set = match set {
            [first, '-', last, rest @ ..] => {
                if (*first..=*last).contains(&letter) {
                    return true;
                }
                rest
            }
            [one, rest @ ..] => {
                if *one == letter {
                    return true;
                }
                rest
            }
            [] => return false,
        };
    }
}

/// The path that somebody typed: a name of `folder`, or a whole path.
pub fn typed(text: &str, folder: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let (Some(rest), Some(home)) = (text.strip_prefix('~'), home)
        && (rest.is_empty() || rest.starts_with('/'))
    {
        return Some(home.join(rest.trim_start_matches('/')));
    }
    match Path::new(text) {
        path if path.is_absolute() => Some(path.to_path_buf()),
        path => Some(folder?.join(path)),
    }
}

/// Where each file goes in `folder`: with another name when there is one with its own.
pub fn places(folder: &Path, names: &[OsString], exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = Vec::new();
    for wanted in names {
        // Only its name: the program does not choose the folder.
        let Some(wanted) = Path::new(wanted).file_name() else {
            continue;
        };
        let place = folder.join(wanted);
        let taken = |place: &Path| exists(place) || places.iter().any(|other| other == place);
        let place = match taken(&place) {
            true => {
                let wanted = wanted.to_string_lossy();
                folder.join(name::free(&wanted, false, |name| taken(&folder.join(name))))
            }
            false => place,
        };
        places.push(place);
    }
    places
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_patterns_of_the_programs() {
        for (pattern, name) in [
            ("*.png", "a.PNG"),
            ("*.[jJ][pP][gG]", "Photo.jpg"),
            ("*", ""),
            ("*.tar.*", "a.tar.b.tar.gz"),
            ("?.so.[0-9]*", "a.so.12"),
            ("[!a]*", "b"),
            ("[x]", "x"),
            ("a[", "a["),
        ] {
            assert!(matches(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("*.png", "a.png.txt"),
            ("?", ""),
            ("[!a]*", "a"),
            ("*.so.[0-9]", "a.so.b"),
            ("", "a"),
        ] {
            assert!(!matches(pattern, name), "{pattern} {name}");
        }
    }

    #[test]
    fn what_is_typed_is_a_name_or_a_path() {
        let typed = |text| typed(text, Some(Path::new("/srv")), Some(Path::new("/home/ana")));
        assert_eq!(typed(" a b.txt "), Some("/srv/a b.txt".into()));
        assert_eq!(typed("../x"), Some("/srv/../x".into()));
        assert_eq!(typed("~/x"), Some("/home/ana/x".into()));
        assert_eq!(typed("~x"), Some("/srv/~x".into()));
        assert_eq!(typed("/etc"), Some("/etc".into()));
        assert_eq!(typed(" "), None);
    }

    #[test]
    fn the_files_saved_together_never_replace_another() {
        let names = ["a.txt", "a.txt", "../../b.txt", "c.txt"].map(OsString::from);
        let exists = |path: &Path| path == Path::new("/srv/c.txt");
        let found = places(Path::new("/srv"), &names, exists);
        assert_eq!(found[0], Path::new("/srv/a.txt"));
        assert_ne!(found[1], found[0]);
        assert_eq!(found[2], Path::new("/srv/b.txt"));
        assert_ne!(found[3], Path::new("/srv/c.txt"));
        assert!(
            found
                .iter()
                .all(|path| path.parent() == Some(Path::new("/srv")))
        );
    }
}
