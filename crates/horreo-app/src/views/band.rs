//! Selecting with a rectangle drawn on the empty part of the icon and list views.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::state::settings::ViewMode;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    CELL_GAP_X, CELL_GAP_Y, CELL_NAME_ROOM, CELL_SIDE_ROOM, GRID_PADDING_X, GRID_PADDING_Y,
    LIST_HEADER_HEIGHT, LIST_ROW_HEIGHT,
};

use super::root::AppView;

/// A press that moves less than this is a click.
const THRESHOLD: f32 = 4.0;

/// The rectangle being drawn, in the coordinates of what scrolls.
pub struct Band {
    start: Point<f32>,
    end: Point<f32>,
    /// What was selected before it, kept with Ctrl or Shift.
    kept: Vec<PathBuf>,
}

/// Where the items are.
#[derive(Clone, Copy)]
struct Layout {
    columns: usize,
    origin: Point<f32>,
    cell: gpui_kit::Size<f32>,
    /// From the start of an item to the start of the next one.
    step: gpui_kit::Size<f32>,
}

impl Layout {
    /// The items a rectangle touches, in order.
    fn touched(&self, from: Point<f32>, to: Point<f32>, count: usize) -> Vec<usize> {
        // The items whose start is before the far side and whose end is after the near one.
        let range = |near: f32, far: f32, origin: f32, cell: f32, step: f32, most: usize| {
            let first = ((near - origin - cell) / step).floor() + 1.0;
            let last = ((far - origin) / step).floor() + 1.0;
            (first.max(0.0) as usize).min(most)..(last.max(0.0) as usize).min(most)
        };
        let columns = range(
            from.x.min(to.x),
            from.x.max(to.x),
            self.origin.x,
            self.cell.width,
            self.step.width,
            self.columns,
        );
        let lines = range(
            from.y.min(to.y),
            from.y.max(to.y),
            self.origin.y,
            self.cell.height,
            self.step.height,
            count.div_ceil(self.columns),
        );
        lines
            .flat_map(|line| columns.clone().map(move |column| (line, column)))
            .map(|(line, column)| line * self.columns + column)
            .filter(|index| *index < count)
            .collect()
    }
}

impl AppView {
    fn band_layout(&self) -> Option<Layout> {
        match self.tab().state.view {
            ViewMode::Icons => {
                let icon = self.settings.icon_size;
                let cell = size(icon + CELL_SIDE_ROOM, icon + CELL_NAME_ROOM);
                Some(Layout {
                    columns: self.grid_columns.get().max(1),
                    origin: point(GRID_PADDING_X, GRID_PADDING_Y),
                    cell,
                    step: size(cell.width + CELL_GAP_X, cell.height + CELL_GAP_Y),
                })
            }
            ViewMode::List => Some(Layout {
                columns: 1,
                origin: point(0.0, 0.0),
                cell: size(f32::MAX, LIST_ROW_HEIGHT),
                step: size(f32::MAX, LIST_ROW_HEIGHT),
            }),
            ViewMode::Columns | ViewMode::Gallery => None,
        }
    }

    /// A position of the mouse in the coordinates of what scrolls.
    pub(super) fn band_point(&self, position: Point<Pixels>) -> Point<f32> {
        let scroll = self.tab().scroll.0.borrow();
        let inside = position - scroll.base_handle.bounds().origin - scroll.base_handle.offset();
        point(inside.x.into(), inside.y.into())
    }

    /// The press on the empty part.
    pub(super) fn start_band(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let keeps = event.modifiers.secondary(cx) || event.modifiers.shift;
        let tab = &mut self.tab_mut().state;
        if !keeps {
            tab.selection.clear();
        }
        let kept = tab.selected_paths();
        if !tab.rows().is_empty() && self.band_layout().is_some() {
            let start = self.band_point(event.position);
            self.band = Some(Band {
                start,
                end: start,
                kept,
            });
        }
        cx.notify();
    }

    pub(super) fn move_band(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.band.is_none() {
            return;
        }
        // The button was released outside the window.
        if event.pressed_button != Some(MouseButton::Left) {
            self.end_band(cx);
            return;
        }
        self.scroll_for_band(event.position);
        let end = self.band_point(event.position);
        let (Some(layout), Some(band)) = (self.band_layout(), &mut self.band) else {
            return;
        };
        band.end = end;
        let (start, kept) = (band.start, band.kept.clone());
        if (end.x - start.x).abs() < THRESHOLD && (end.y - start.y).abs() < THRESHOLD {
            return;
        }
        let tab = &mut self.tab_mut().state;
        let rows = tab.rows();
        let touched = layout
            .touched(start, end, rows.len())
            .into_iter()
            .map(|index| rows[index].entry.path.clone());
        tab.selection.set(kept.into_iter().chain(touched));
        cx.notify();
    }

    /// Past an edge, the files scroll.
    fn scroll_for_band(&self, position: Point<Pixels>) {
        let handle = self.tab().scroll.0.borrow().base_handle.clone();
        let bounds = handle.bounds();
        let past = if position.y < bounds.top() {
            position.y - bounds.top()
        } else if position.y > bounds.bottom() {
            position.y - bounds.bottom()
        } else {
            return;
        };
        let mut offset = handle.offset();
        offset.y = (offset.y - past).clamp(-handle.max_offset().y, px(0.0));
        handle.set_offset(offset);
    }

    pub(super) fn end_band(&mut self, cx: &mut Context<Self>) {
        if self.band.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn render_band(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let band = self.band.as_ref()?;
        let palette = cx.palette();
        let header = match self.tab().state.view {
            ViewMode::List => LIST_HEADER_HEIGHT,
            _ => 0.0,
        };
        let offset = self.tab().scroll.0.borrow().base_handle.offset();
        let left = band.start.x.min(band.end.x) + f32::from(offset.x);
        let top = band.start.y.min(band.end.y) + f32::from(offset.y) + header;
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px((band.start.x - band.end.x).abs()))
                .h(px((band.start.y - band.end.y).abs()))
                .border_1()
                .border_color(palette.accent)
                .bg(palette.accent.opacity(0.12)),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, size};

    use super::Layout;

    #[test]
    fn a_rectangle_touches_the_cells_it_crosses() {
        let layout = Layout {
            columns: 3,
            origin: point(10.0, 10.0),
            cell: size(100.0, 100.0),
            step: size(110.0, 110.0),
        };
        // From the gap after the first column to the middle of the second line.
        let touched = layout.touched(point(115.0, 50.0), point(300.0, 150.0), 5);
        assert_eq!(touched, [1, 2, 4]);
        // The same one drawn the other way.
        let back = layout.touched(point(300.0, 150.0), point(115.0, 50.0), 5);
        assert_eq!(back, touched);
        // The margin touches nothing.
        assert!(
            layout
                .touched(point(0.0, 0.0), point(5.0, 300.0), 5)
                .is_empty()
        );
    }
}
