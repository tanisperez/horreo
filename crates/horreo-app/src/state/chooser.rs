//! Choosing files for another program: what the name field says, and what happens with what is
//! chosen. Looking at the disk is up to the view.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use horreo_core::Entry;
use horreo_core::choose::{Ask, Question, Wanted};

use super::format;
use super::selection::Selection;

/// The question, and what the name field was given from the selection.
pub struct Choosing {
    pub question: Question,
    told: Selection,
    /// The text of the field while nobody types another one: then the selection is the answer.
    written: String,
}

/// What a path turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Folder,
    File,
    /// It does not exist, and its folder does.
    New,
    Nowhere,
}

/// What to do with what was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    Enter(PathBuf),
    Done(Vec<PathBuf>),
    /// Done too, when the user says yes.
    Replace(PathBuf),
    Missing,
    NotAFolder,
}

impl Seen {
    /// It reads the disk.
    pub fn of(path: &Path) -> Self {
        if path.is_dir() {
            Seen::Folder
        } else if path.symlink_metadata().is_ok() {
            Seen::File
        } else if path.parent().is_some_and(Path::is_dir) {
            Seen::New
        } else {
            Seen::Nowhere
        }
    }
}

impl Choosing {
    pub fn new(question: Question) -> Self {
        let written = match &question.ask {
            Ask::Save { name } => name.clone(),
            _ => String::new(),
        };
        Self {
            question,
            told: Selection::default(),
            written,
        }
    }

    /// The name that the field starts with.
    pub fn name(&self) -> &str {
        &self.written
    }

    /// Which items are shown.
    pub fn wanted(&self) -> Wanted {
        let current = self.question.types.get(self.question.current);
        match self.question.ask.is_folder() {
            true => Wanted::Folders,
            false => Wanted::Files(current.cloned().unwrap_or_default()),
        }
    }

    /// Whether the selection is another one since the last time.
    pub fn is_new(&self, selection: &Selection) -> bool {
        self.told != *selection
    }

    /// The text that the field gets from a selection. None leaves it as it is.
    pub fn told(
        &mut self,
        selection: &Selection,
        entries: &[Arc<Entry>],
        typed: &str,
    ) -> Option<String> {
        self.told = selection.clone();
        let folders = self.question.ask.is_folder();
        let named: Vec<_> = entries
            .iter()
            .filter(|entry| entry.is_folder() == folders)
            .collect();
        let text = match (&self.question.ask, named.as_slice()) {
            (Ask::SaveAll { .. }, _) | (Ask::Save { .. }, [] | [_, _, ..]) => return None,
            // What somebody typed stays.
            (_, []) if typed != self.written => return None,
            (_, []) => String::new(),
            (_, [one]) => one.name.clone(),
            (_, several) => format::items(several.len()),
        };
        self.written.clone_from(&text);
        Some(text)
    }

    /// The selection is the answer, and not what the field has.
    pub fn by_selection(&self, typed: &str) -> bool {
        !self.question.ask.is_save() && typed == self.written
    }

    /// Whether there is something to choose. `folder` is the one on screen.
    pub fn is_ready(&self, typed: &str, folder: Option<&Path>) -> bool {
        match &self.question.ask {
            Ask::SaveAll { .. } => folder.is_some(),
            Ask::Save { .. } => !typed.trim().is_empty(),
            _ if !self.by_selection(typed) => !typed.trim().is_empty(),
            Ask::Folder { several } => folder.is_some() && (*several || self.told.len() < 2),
            Ask::Open { several } => {
                let count = self.told.len();
                folder.is_some() && count > 0 && (*several || count == 1)
            }
        }
    }

    /// What the selection answers. `folder` is the one on screen.
    pub fn selected(&self, entries: &[Arc<Entry>], folder: Option<&Path>) -> Option<Next> {
        let folders = self.question.ask.is_folder();
        if let ([entry], false) = (entries, folders)
            && entry.is_folder()
        {
            return Some(Next::Enter(entry.path.clone()));
        }
        let paths: Vec<PathBuf> = entries
            .iter()
            .filter(|entry| entry.is_folder() == folders)
            .map(|entry| entry.path.clone())
            .collect();
        match (paths.is_empty(), folders) {
            (false, _) => Some(Next::Done(paths)),
            (true, true) => Some(Next::Done(vec![folder?.to_path_buf()])),
            (true, false) => None,
        }
    }

    /// What a path that was typed answers.
    pub fn path(&self, path: PathBuf, seen: Seen) -> Next {
        match (&self.question.ask, seen) {
            (Ask::Folder { .. }, Seen::Folder) => Next::Done(vec![path]),
            (Ask::Folder { .. }, Seen::File) => Next::NotAFolder,
            (_, Seen::Folder) => Next::Enter(path),
            (Ask::Save { .. }, Seen::File) => Next::Replace(path),
            (Ask::Save { .. }, Seen::New) | (_, Seen::File) => Next::Done(vec![path]),
            (_, Seen::New | Seen::Nowhere) => Next::Missing,
        }
    }
}

#[cfg(test)]
mod tests {
    use horreo_core::EntryKind;
    use horreo_core::choose::FileType;
    use pretty_assertions::assert_eq;

    use super::*;

    fn choosing(ask: Ask) -> Choosing {
        Choosing::new(Question {
            ask,
            title: String::new(),
            accept: None,
            folder: None,
            types: vec![FileType {
                label: "Pictures".to_string(),
                patterns: vec!["*.png".to_string()],
            }],
            current: 0,
            choices: Vec::new(),
        })
    }

    fn entry(name: &str, kind: EntryKind) -> Arc<Entry> {
        Arc::new(Entry {
            name: name.to_string(),
            path: Path::new("/srv").join(name),
            kind,
            size: None,
            modified: None,
            hidden: false,
            symlink: false,
        })
    }

    fn select(choosing: &mut Choosing, entries: &[Arc<Entry>], typed: &str) -> Option<String> {
        let mut selection = Selection::default();
        selection.set(entries.iter().map(|entry| entry.path.clone()));
        choosing.told(&selection, entries, typed)
    }

    #[test]
    fn only_the_type_of_the_program_is_shown() {
        let (photo, text) = (
            entry("a.PNG", EntryKind::File),
            entry("a.txt", EntryKind::File),
        );
        let folder = entry("b", EntryKind::Folder);
        let open = choosing(Ask::Open { several: false }).wanted();
        assert!(open.accepts(&photo) && open.accepts(&folder) && !open.accepts(&text));
        let folders = choosing(Ask::Folder { several: false }).wanted();
        assert!(folders.accepts(&folder) && !folders.accepts(&photo));
    }

    #[test]
    fn a_file_is_opened_and_a_folder_entered() {
        let mut open = choosing(Ask::Open { several: false });
        assert!(!open.is_ready("", Some(Path::new("/srv"))));
        let (file, folder) = (
            entry("a.png", EntryKind::File),
            entry("b", EntryKind::Folder),
        );
        let files = [file.clone()];
        assert_eq!(select(&mut open, &files, ""), Some("a.png".to_string()));
        assert!(open.is_ready("a.png", Some(Path::new("/srv"))));
        assert!(!open.is_ready("a.png", None), "in the trash");
        assert_eq!(
            open.selected(&files, None),
            Some(Next::Done(vec!["/srv/a.png".into()]))
        );
        assert_eq!(
            open.selected(&[folder], None),
            Some(Next::Enter("/srv/b".into()))
        );
        // Typing something else makes the selection not count.
        assert!(!open.by_selection("c.png"));
        assert_eq!(open.path("/srv/c.png".into(), Seen::New), Next::Missing);
        // And it stays when nothing is selected.
        assert_eq!(select(&mut open, &[], "c.png"), None);
    }

    #[test]
    fn several_only_when_the_program_takes_them() {
        let files = [
            entry("a.png", EntryKind::File),
            entry("b.png", EntryKind::File),
        ];
        for several in [false, true] {
            let mut open = choosing(Ask::Open { several });
            let text = select(&mut open, &files, "").unwrap_or_default();
            assert_eq!(open.is_ready(&text, Some(Path::new("/srv"))), several);
        }
    }

    #[test]
    fn a_folder_is_the_selected_one_or_the_one_on_screen() {
        let choosing = choosing(Ask::Folder { several: false });
        let here = Path::new("/srv");
        assert!(choosing.is_ready("", Some(here)));
        assert_eq!(
            choosing.selected(&[], Some(here)),
            Some(Next::Done(vec![here.into()]))
        );
        assert_eq!(
            choosing.selected(&[entry("b", EntryKind::Folder)], Some(here)),
            Some(Next::Done(vec!["/srv/b".into()]))
        );
    }

    #[test]
    fn saving_asks_before_it_replaces() {
        let mut save = choosing(Ask::Save {
            name: "new.png".to_string(),
        });
        assert_eq!(save.name(), "new.png");
        assert!(!save.by_selection("new.png"));
        let path = PathBuf::from("/srv/new.png");
        assert_eq!(
            save.path(path.clone(), Seen::New),
            Next::Done(vec![path.clone()])
        );
        assert_eq!(
            save.path(path.clone(), Seen::File),
            Next::Replace(path.clone())
        );
        assert_eq!(
            save.path(path.clone(), Seen::Folder),
            Next::Enter(path.clone())
        );
        assert_eq!(save.path(path, Seen::Nowhere), Next::Missing);
        // A file gives its name, and a folder leaves the one there was.
        let folder = [entry("b", EntryKind::Folder)];
        assert_eq!(select(&mut save, &folder, "new.png"), None);
        let file = [entry("old.png", EntryKind::File)];
        assert_eq!(
            select(&mut save, &file, "new.png"),
            Some("old.png".to_string())
        );
    }
}
