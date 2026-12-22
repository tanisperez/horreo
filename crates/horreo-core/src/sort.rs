//! How a folder is ordered: folders first, then by one column, with the numbers inside a name
//! compared as numbers (`IMG_9` before `IMG_10`).

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::SystemTime;

use crate::entry::{Entry, FileKind};

/// The column a folder is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum SortKey {
    #[default]
    Name,
    Modified,
    Size,
    Kind,
}

impl SortKey {
    /// In the order of the columns of the list view.
    pub const ALL: [SortKey; 4] = [
        SortKey::Name,
        SortKey::Modified,
        SortKey::Size,
        SortKey::Kind,
    ];
}

/// The direction of a [`SortKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

/// A column and its direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Sorting {
    pub key: SortKey,
    pub order: SortOrder,
}

impl Sorting {
    /// What a click on the header of `key` gives: the other direction on the sorted column, the
    /// natural one of a new column (the newest and the biggest first).
    pub fn toggled(self, key: SortKey) -> Self {
        let order = if self.key == key {
            match self.order {
                SortOrder::Ascending => SortOrder::Descending,
                SortOrder::Descending => SortOrder::Ascending,
            }
        } else {
            match key {
                SortKey::Name | SortKey::Kind => SortOrder::Ascending,
                SortKey::Modified | SortKey::Size => SortOrder::Descending,
            }
        };
        Sorting { key, order }
    }
}

/// Sorts `entries` in place. Folders stay first in both directions, and equal entries fall back
/// to their name, so the order never depends on how the disk returned them.
pub fn sort_entries(entries: &mut Vec<Arc<Entry>>, sorting: Sorting) {
    // The names are prepared once: comparing them letter by letter takes a second with a hundred
    // thousand files.
    let mut keyed: Vec<(Vec<u8>, Column, Arc<Entry>)> = std::mem::take(entries)
        .into_iter()
        .map(|entry| {
            (
                name_key(&entry.name),
                Column::of(&entry, sorting.key),
                entry,
            )
        })
        .collect();
    keyed.sort_unstable_by(|(a_name, a_column, a), (b_name, b_column, b)| {
        let by_name = || a_name.cmp(b_name).then_with(|| a.name.cmp(&b.name));
        let by_column = match sorting.key {
            SortKey::Name => by_name(),
            _ => a_column.cmp(b_column),
        };
        let by_column = match sorting.order {
            SortOrder::Ascending => by_column,
            SortOrder::Descending => by_column.reverse(),
        };
        b.is_folder()
            .cmp(&a.is_folder())
            .then(by_column)
            .then_with(by_name)
            // Two folders of a search may have a file with the same name.
            .then_with(|| a.path.cmp(&b.path))
    });
    entries.extend(keyed.into_iter().map(|(_, _, entry)| entry));
}

/// What an entry has in the column that sorts, besides its name.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Column {
    Name,
    Modified(Option<SystemTime>),
    Size(Option<u64>),
    Kind(FileKind, String),
}

impl Column {
    fn of(entry: &Entry, key: SortKey) -> Self {
        match key {
            SortKey::Name => Column::Name,
            SortKey::Modified => Column::Modified(entry.modified),
            SortKey::Size => Column::Size(entry.size),
            SortKey::Kind => Column::Kind(entry.file_kind(), entry.extension()),
        }
    }
}

/// Compares two names as people do: ignoring case and the accents of Spanish, Galician and
/// Italian, and with each run of digits as one number.
pub fn compare_names(a: &str, b: &str) -> Ordering {
    name_key(a).cmp(&name_key(b)).then_with(|| a.cmp(b))
}

/// Bytes that sort as [`compare_names`] does.
fn name_key(name: &str) -> Vec<u8> {
    let mut key = Vec::with_capacity(name.len() + 4);
    let bytes = name.as_bytes();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte.is_ascii_digit() {
            let run = bytes[index..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            let number = &bytes[index..index + run];
            let zeros = number.iter().take_while(|digit| **digit == b'0').count();
            let number = &number[zeros..];
            // Without leading zeros, the longer number is the bigger one: no overflow. The mark
            // keeps numbers where digits go among the other characters.
            key.push(b'0');
            key.extend((number.len() as u32).to_be_bytes());
            key.extend(number);
            index += run;
        } else if byte.is_ascii() {
            key.push(byte.to_ascii_lowercase());
            index += 1;
        } else {
            let Some(letter) = name[index..].chars().next() else {
                break;
            };
            fold(letter, &mut key);
            index += letter.len_utf8();
        }
    }
    key
}

/// Adds a letter without case or accent. `ñ` sorts right after `n`.
fn fold(letter: char, key: &mut Vec<u8>) {
    let lower = letter.to_lowercase().next().unwrap_or(letter);
    let plain = match lower {
        'á' | 'à' | 'ä' | 'â' => b'a',
        'é' | 'è' | 'ë' | 'ê' => b'e',
        'í' | 'ì' | 'ï' | 'î' => b'i',
        'ó' | 'ò' | 'ö' | 'ô' => b'o',
        'ú' | 'ù' | 'ü' | 'û' => b'u',
        // Higher than any byte of a letter, so it goes after an `n` followed by anything.
        'ñ' => {
            key.extend([b'n', 0xff]);
            return;
        }
        other => {
            key.extend(other.encode_utf8(&mut [0; 4]).as_bytes());
            return;
        }
    };
    key.push(plain);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use pretty_assertions::assert_eq;

    use super::*;
    use crate::entry::EntryKind;

    fn entry(name: &str, kind: EntryKind, size: u64, age: u64) -> Arc<Entry> {
        Arc::new(Entry {
            name: name.into(),
            path: format!("/x/{name}").into(),
            kind,
            size: (kind == EntryKind::File).then_some(size),
            modified: Some(UNIX_EPOCH + Duration::from_secs(age)),
            hidden: false,
            symlink: false,
        })
    }

    fn names(entries: &[Arc<Entry>]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn numbers_inside_a_name_compare_as_numbers() {
        assert_eq!(compare_names("IMG_9.jpg", "IMG_10.jpg"), Ordering::Less);
        assert_eq!(compare_names("a007", "a7"), Ordering::Less);
        assert_eq!(
            compare_names("v99999999999999999999999", "v100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn numbers_and_the_letter_after_n_keep_their_place() {
        for (before, after) in [
            ("a", "a1"),
            ("a!", "a1"),
            ("a1", "ab"),
            ("a1b", "a01c"),
            ("a0", "a1"),
            ("nz", "ñ"),
            ("ñz", "o"),
            ("a 2", "a 10"),
            ("file", "file.txt"),
        ] {
            assert_eq!(
                compare_names(before, after),
                Ordering::Less,
                "{before} {after}"
            );
        }
        assert_ne!(compare_names("a007", "a7"), Ordering::Equal);
    }

    #[test]
    fn case_and_accents_do_not_split_the_list() {
        let mut list = ["Zeta", "ámbar", "Árbol", "beta", "nube", "ñu", "oso"];
        list.sort_by(|a, b| compare_names(a, b));
        assert_eq!(
            list,
            ["ámbar", "Árbol", "beta", "nube", "ñu", "oso", "Zeta"]
        );
    }

    #[test]
    fn folders_stay_first_in_both_directions() {
        let mut list = vec![
            entry("b.txt", EntryKind::File, 5, 30),
            entry("Docs", EntryKind::Folder, 0, 10),
            entry("a.txt", EntryKind::File, 9, 20),
        ];
        sort_entries(&mut list, Sorting::default());
        assert_eq!(names(&list), ["Docs", "a.txt", "b.txt"]);
        sort_entries(
            &mut list,
            Sorting {
                key: SortKey::Name,
                order: SortOrder::Descending,
            },
        );
        assert_eq!(names(&list), ["Docs", "b.txt", "a.txt"]);
    }

    #[test]
    fn a_header_click_starts_with_the_newest_and_the_biggest() {
        let by_size = Sorting::default().toggled(SortKey::Size);
        assert_eq!(by_size.order, SortOrder::Descending);
        assert_eq!(by_size.toggled(SortKey::Size).order, SortOrder::Ascending);
        let mut list = vec![
            entry("small", EntryKind::File, 1, 0),
            entry("big", EntryKind::File, 100, 0),
        ];
        sort_entries(&mut list, by_size);
        assert_eq!(names(&list), ["big", "small"]);
    }
}
