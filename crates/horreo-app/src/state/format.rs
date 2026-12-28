//! Sizes, dates and types as text, in the language of the app.

use std::time::SystemTime;

use chrono::{DateTime, Datelike, Local, Timelike};
use horreo_core::{Entry, FileKind, size};
use rust_i18n::t;
use telaio_app::number::{format_decimal, format_integer};

use super::locale::plural;

/// `4,2 MB`.
pub fn bytes(bytes: u64) -> String {
    let size = size::readable(bytes);
    format!(
        "{} {}",
        format_decimal(size.value, size.decimals),
        size.unit
    )
}

/// The size of an item, a dash for a folder: its size would mean reading all of it.
pub fn entry_size(entry: &Entry) -> String {
    entry.size.map_or_else(|| "-".to_string(), bytes)
}

/// `Today, 10:24`, `Yesterday, 18:02` or `12 Nov 2026`.
pub fn date(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return "-".to_string();
    };
    relative_date(time.into(), Local::now())
}

fn relative_date(time: DateTime<Local>, now: DateTime<Local>) -> String {
    let clock = format!("{}:{:02}", time.hour(), time.minute());
    match (now.date_naive() - time.date_naive()).num_days() {
        0 => t!("date.today", time = clock).into_owned(),
        1 => t!("date.yesterday", time = clock).into_owned(),
        _ => day(time),
    }
}

/// `12 Nov 2026`.
fn day(time: DateTime<Local>) -> String {
    let months = t!("date.months");
    let month = months
        .split(' ')
        .nth(time.month0() as usize)
        .unwrap_or_default();
    format!("{} {month} {}", time.day(), time.year())
}

/// The day and the time, for the details of one item.
pub fn full_date(time: Option<SystemTime>) -> String {
    let Some(time) = time else {
        return "-".to_string();
    };
    let time: DateTime<Local> = time.into();
    format!("{}, {}:{:02}", day(time), time.hour(), time.minute())
}

/// The type column: `Folder`, `PDF document`, `RS file`.
pub fn kind(entry: &Entry) -> String {
    let extension = entry.extension().to_uppercase();
    let named = match entry.file_kind() {
        FileKind::Folder => return t!("kind.folder").into_owned(),
        FileKind::Image => t!("kind.image", ext = extension),
        FileKind::Video => t!("kind.video", ext = extension),
        FileKind::Audio => t!("kind.audio", ext = extension),
        FileKind::Pdf => t!("kind.pdf"),
        FileKind::Document => t!("kind.document", ext = extension),
        FileKind::Spreadsheet => t!("kind.spreadsheet", ext = extension),
        FileKind::Presentation => t!("kind.presentation", ext = extension),
        FileKind::Archive => t!("kind.archive", ext = extension),
        FileKind::DiskImage => t!("kind.disk_image", ext = extension),
        FileKind::Code => t!("kind.code", ext = extension),
        FileKind::Text => t!("kind.text", ext = extension),
        FileKind::Program => t!("kind.program", ext = extension),
        FileKind::Other if extension.is_empty() => t!("kind.file"),
        FileKind::Other => t!("kind.unknown", ext = extension),
    };
    named.into_owned()
}

/// `1 item`, `248 items`.
pub fn items(count: usize) -> String {
    plural("status.items", count)
}

/// `2,140 of 8,312 items`, while a folder is read.
pub fn items_read(read: usize, total: usize) -> String {
    t!(
        "content.opening_items",
        read = format_integer(read as u64),
        total = format_integer(total as u64)
    )
    .into_owned()
}

/// `3 of 248 selected`.
pub fn selected(count: usize, total: usize) -> String {
    t!(
        "status.selected",
        count = format_integer(count as u64),
        total = format_integer(total as u64)
    )
    .into_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use chrono::TimeZone;
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn close_dates_say_the_day_and_the_time() {
        let at = |day, hour| Local.with_ymd_and_hms(2026, 11, day, hour, 5, 0).unwrap();
        let now = at(12, 9);
        assert_eq!(relative_date(at(12, 0), now), "Today, 0:05");
        assert_eq!(relative_date(at(11, 23), now), "Yesterday, 23:05");
        assert_eq!(relative_date(at(3, 8), now), "3 Nov 2026");
        assert_eq!(relative_date(at(13, 8), now), "13 Nov 2026", "the future");
    }

    #[test]
    fn every_language_has_twelve_months() {
        for language in super::super::locale::Language::ALL {
            let months = t!("date.months", locale = language.code());
            assert_eq!(months.split(' ').count(), 12, "{}", language.code());
        }
    }
}
