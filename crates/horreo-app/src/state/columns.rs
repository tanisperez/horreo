//! The widths of the columns of the list view, and what dragging a line between two does. The name
//! takes the room the others leave.

use serde::{Deserialize, Serialize};

use crate::theme::metrics::{
    LIST_COLUMN_MIN, LIST_DATE_WIDTH, LIST_FOLDER_WIDTH, LIST_KIND_WIDTH, LIST_NAME_MIN,
    LIST_SIZE_WIDTH,
};

/// A column after the name, in the order they show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListColumn {
    /// The folder of a match, while searching.
    Folder,
    Date,
    Size,
    Kind,
}

impl ListColumn {
    fn default_width(self) -> f32 {
        match self {
            ListColumn::Folder => LIST_FOLDER_WIDTH,
            ListColumn::Date => LIST_DATE_WIDTH,
            ListColumn::Size => LIST_SIZE_WIDTH,
            ListColumn::Kind => LIST_KIND_WIDTH,
        }
    }
}

/// The same in every folder and tab, kept in `window.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListWidths {
    folder: f32,
    date: f32,
    size: f32,
    kind: f32,
}

impl Default for ListWidths {
    fn default() -> Self {
        Self {
            folder: LIST_FOLDER_WIDTH,
            date: LIST_DATE_WIDTH,
            size: LIST_SIZE_WIDTH,
            kind: LIST_KIND_WIDTH,
        }
    }
}

impl ListWidths {
    pub fn get(&self, column: ListColumn) -> f32 {
        let width = match column {
            ListColumn::Folder => self.folder,
            ListColumn::Date => self.date,
            ListColumn::Size => self.size,
            ListColumn::Kind => self.kind,
        };
        // The file can be edited by hand.
        match width.is_finite() {
            true => width.max(LIST_COLUMN_MIN),
            false => column.default_width(),
        }
    }

    fn set(&mut self, column: ListColumn, width: f32) {
        match column {
            ListColumn::Folder => self.folder = width,
            ListColumn::Date => self.date = width,
            ListColumn::Size => self.size = width,
            ListColumn::Kind => self.kind = width,
        }
    }

    fn sum(&self, columns: &[ListColumn]) -> f32 {
        columns.iter().map(|column| self.get(*column)).sum()
    }

    /// The widths to draw `shown` with in `room` pixels: narrower than chosen when the name would
    /// not have its minimum, each in proportion to what it can lose.
    pub fn fitted(&self, shown: &[ListColumn], room: f32) -> ListWidths {
        let excess = self.sum(shown) + LIST_NAME_MIN - room;
        let slack = self.sum(shown) - shown.len() as f32 * LIST_COLUMN_MIN;
        let mut fitted = *self;
        if excess > 0.0 && slack > 0.0 {
            let share = (excess / slack).min(1.0);
            for column in shown {
                let width = self.get(*column);
                fitted.set(*column, width - (width - LIST_COLUMN_MIN) * share);
            }
        }
        fitted
    }

    /// Where the line before each of `shown` is, from the left of `room`.
    pub fn lines(&self, shown: &[ListColumn], room: f32) -> Vec<f32> {
        (0..shown.len())
            .map(|index| room - self.sum(&shown[index..]))
            .collect()
    }

    /// The widths after dragging the line before `shown[index]` to `position`. Only the columns at
    /// its sides change.
    pub fn dragged(
        &self,
        shown: &[ListColumn],
        index: usize,
        position: f32,
        room: f32,
    ) -> ListWidths {
        let mut widths = self.fitted(shown, room);
        let (Some(line), Some(right)) = (
            widths.lines(shown, room).get(index).copied(),
            shown.get(index).copied(),
        ) else {
            return widths;
        };
        let left = index.checked_sub(1).map(|index| shown[index]);
        // At the left of the first line there is only the name.
        let left_room = match left {
            Some(left) => widths.get(left) - LIST_COLUMN_MIN,
            None => line - LIST_NAME_MIN,
        };
        let right_room = widths.get(right) - LIST_COLUMN_MIN;
        let moved = (position - line).clamp(-left_room.max(0.0), right_room.max(0.0));
        widths.set(right, widths.get(right) - moved);
        if let Some(left) = left {
            widths.set(left, widths.get(left) + moved);
        }
        widths
    }

    /// The columns at the sides of a line, as wide as at first.
    pub fn reset(&mut self, shown: &[ListColumn], index: usize) {
        for column in shown.iter().take(index + 1).skip(index.saturating_sub(1)) {
            self.set(*column, column.default_width());
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::ListColumn::{Date, Kind, Size};
    use super::*;

    const SHOWN: [ListColumn; 3] = [Date, Size, Kind];
    const ROOM: f32 = 1000.0;

    #[test]
    fn a_line_moves_what_is_at_its_sides() {
        let widths = ListWidths::default();
        let line = widths.lines(&SHOWN, ROOM)[1];
        let dragged = widths.dragged(&SHOWN, 1, line + 20.0, ROOM);
        assert_eq!(dragged.get(Date), LIST_DATE_WIDTH + 20.0);
        assert_eq!(dragged.get(Size), LIST_SIZE_WIDTH - 20.0);
        assert_eq!(dragged.get(Kind), LIST_KIND_WIDTH);
        assert_eq!(dragged.lines(&SHOWN, ROOM)[1], line + 20.0);
    }

    #[test]
    fn the_first_line_takes_its_room_from_the_name() {
        let widths = ListWidths::default();
        let line = widths.lines(&SHOWN, ROOM)[0];
        let dragged = widths.dragged(&SHOWN, 0, line - 50.0, ROOM);
        assert_eq!(dragged.get(Date), LIST_DATE_WIDTH + 50.0);
        assert_eq!(dragged.get(Size), LIST_SIZE_WIDTH);
    }

    #[test]
    fn no_column_disappears() {
        let widths = ListWidths::default();
        let far = widths.dragged(&SHOWN, 1, 5000.0, ROOM);
        assert_eq!(far.get(Size), LIST_COLUMN_MIN);
        let near = widths.dragged(&SHOWN, 0, -5000.0, ROOM);
        assert_eq!(near.lines(&SHOWN, ROOM)[0], LIST_NAME_MIN);
    }

    #[test]
    fn a_narrow_window_keeps_room_for_the_name() {
        let wide = ListWidths {
            date: 400.0,
            kind: 400.0,
            ..ListWidths::default()
        };
        let fitted = wide.fitted(&SHOWN, 700.0);
        assert!((fitted.lines(&SHOWN, 700.0)[0] - LIST_NAME_MIN).abs() < 0.01);
        assert_eq!(wide.fitted(&SHOWN, 2000.0), wide);
    }

    #[test]
    fn a_reset_gives_both_sides_their_width_back() {
        let mut widths = ListWidths {
            date: 300.0,
            size: 200.0,
            kind: 250.0,
            ..ListWidths::default()
        };
        widths.reset(&SHOWN, 1);
        assert_eq!(widths.get(Date), LIST_DATE_WIDTH);
        assert_eq!(widths.get(Size), LIST_SIZE_WIDTH);
        assert_eq!(widths.get(Kind), 250.0);
    }
}
