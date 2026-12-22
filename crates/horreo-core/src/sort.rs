//! How a folder is ordered: folders first, then by one column, with the numbers inside a name
//! compared as numbers (`IMG_9` before `IMG_10`).

use std::cmp::Ordering;
use std::iter::Peekable;
use std::str::Chars;

use crate::entry::Entry;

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
pub fn sort_entries(entries: &mut [Entry], sorting: Sorting) {
    entries.sort_by(|a, b| {
        b.is_folder().cmp(&a.is_folder()).then_with(|| {
            let by_key = match sorting.key {
                SortKey::Name => compare_names(&a.name, &b.name),
                SortKey::Modified => a.modified.cmp(&b.modified),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Kind => a
                    .file_kind()
                    .cmp(&b.file_kind())
                    .then_with(|| a.extension().cmp(&b.extension())),
            };
            let by_key = match sorting.order {
                SortOrder::Ascending => by_key,
                SortOrder::Descending => by_key.reverse(),
            };
            by_key.then_with(|| compare_names(&a.name, &b.name))
        })
    });
}

/// Compares two names as people do: ignoring case and the accents of Spanish, Galician and
/// Italian, and with each run of digits as one number.
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x, y) = (digits(&mut left), digits(&mut right));
                // Without leading zeros, the longer number is the bigger one: no overflow.
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = fold(x).cmp(&fold(y));
                if order != Ordering::Equal {
                    return order;
                }
                left.next();
                right.next();
            }
        }
    }
}

/// Takes a run of digits, without its leading zeros.
fn digits(chars: &mut Peekable<Chars>) -> String {
    let mut number = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        if !(number.is_empty() && digit == '0') {
            number.push(digit);
        }
    }
    number
}

/// A letter without case or accent. `ñ` sorts right after `n`.
fn fold(letter: char) -> (char, u8) {
    let lower = letter.to_lowercase().next().unwrap_or(letter);
    match lower {
        'á' | 'à' | 'ä' | 'â' => ('a', 0),
        'é' | 'è' | 'ë' | 'ê' => ('e', 0),
        'í' | 'ì' | 'ï' | 'î' => ('i', 0),
        'ó' | 'ò' | 'ö' | 'ô' => ('o', 0),
        'ú' | 'ù' | 'ü' | 'û' => ('u', 0),
        'ñ' => ('n', 1),
        other => (other, 0),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use pretty_assertions::assert_eq;

    use super::*;
    use crate::entry::EntryKind;

    fn entry(name: &str, kind: EntryKind, size: u64, age: u64) -> Entry {
        Entry {
            name: name.into(),
            path: format!("/x/{name}").into(),
            kind,
            size: (kind == EntryKind::File).then_some(size),
            modified: Some(UNIX_EPOCH + Duration::from_secs(age)),
            hidden: false,
            symlink: false,
        }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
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
