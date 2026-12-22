//! What narrows a search: the kind of file and when it was changed.

use std::time::SystemTime;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate};
use horreo_core::{Entry, FileKind};
use rust_i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindFilter {
    Folder,
    Document,
    Image,
    Audio,
    Video,
    Archive,
    Code,
}

impl KindFilter {
    pub const ALL: [KindFilter; 7] = [
        KindFilter::Folder,
        KindFilter::Document,
        KindFilter::Image,
        KindFilter::Audio,
        KindFilter::Video,
        KindFilter::Archive,
        KindFilter::Code,
    ];

    pub fn label(self) -> String {
        match self {
            KindFilter::Folder => t!("filter.folder"),
            KindFilter::Document => t!("filter.document"),
            KindFilter::Image => t!("filter.image"),
            KindFilter::Audio => t!("filter.audio"),
            KindFilter::Video => t!("filter.video"),
            KindFilter::Archive => t!("filter.archive"),
            KindFilter::Code => t!("filter.code"),
        }
        .into_owned()
    }

    pub fn accepts(self, entry: &Entry) -> bool {
        use FileKind::*;
        let kind = entry.file_kind();
        match self {
            KindFilter::Folder => kind == FileKind::Folder,
            KindFilter::Document => {
                matches!(kind, Pdf | Document | Spreadsheet | Presentation | Text)
            }
            KindFilter::Image => kind == Image,
            KindFilter::Audio => kind == Audio,
            KindFilter::Video => kind == Video,
            KindFilter::Archive => matches!(kind, Archive | DiskImage),
            KindFilter::Code => kind == Code,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateFilter {
    Today,
    Week,
    Month,
    Year,
}

impl DateFilter {
    pub const ALL: [DateFilter; 4] = [
        DateFilter::Today,
        DateFilter::Week,
        DateFilter::Month,
        DateFilter::Year,
    ];

    pub fn label(self) -> String {
        match self {
            DateFilter::Today => t!("filter.today"),
            DateFilter::Week => t!("filter.week"),
            DateFilter::Month => t!("filter.month"),
            DateFilter::Year => t!("filter.year"),
        }
        .into_owned()
    }

    /// The first day it accepts.
    fn start(self, today: NaiveDate) -> NaiveDate {
        match self {
            DateFilter::Today => today,
            DateFilter::Week => today.checked_sub_days(Days::new(6)).unwrap_or(today),
            DateFilter::Month => today.with_day(1).unwrap_or(today),
            DateFilter::Year => today.with_ordinal(1).unwrap_or(today),
        }
    }

    pub fn accepts(self, modified: Option<SystemTime>, today: NaiveDate) -> bool {
        modified.is_some_and(|time| DateTime::<Local>::from(time).date_naive() >= self.start(today))
    }
}

/// The char positions of the first `text` in `name`, ignoring case, to draw them highlighted.
pub fn positions(name: &str, text: &str) -> Vec<usize> {
    let lower = |text: &str| -> Vec<char> {
        text.chars()
            .map(|letter| letter.to_lowercase().next().unwrap_or(letter))
            .collect()
    };
    let (name, text) = (lower(name), lower(text.trim()));
    if text.is_empty() {
        return Vec::new();
    }
    name.windows(text.len())
        .position(|part| part == text)
        .map(|start| (start..start + text.len()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use chrono::TimeZone;
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn dates_count_from_the_start_of_the_period() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let at = |month, day| {
            let time = Local.with_ymd_and_hms(2026, month, day, 0, 0, 1).unwrap();
            Some(SystemTime::from(time))
        };
        assert!(DateFilter::Today.accepts(at(12, 22), today));
        assert!(!DateFilter::Today.accepts(at(12, 21), today));
        assert!(DateFilter::Week.accepts(at(12, 16), today));
        assert!(!DateFilter::Week.accepts(at(12, 15), today));
        assert!(DateFilter::Month.accepts(at(12, 1), today));
        assert!(DateFilter::Year.accepts(at(1, 1), today));
        assert!(!DateFilter::Year.accepts(None, today));
    }

    #[test]
    fn a_match_ignores_case_and_counts_letters() {
        assert_eq!(positions("Ñu Factura.pdf", "FACT"), [3, 4, 5, 6]);
        assert!(positions("a", "abc").is_empty());
        assert!(positions("a", " ").is_empty());
    }
}
