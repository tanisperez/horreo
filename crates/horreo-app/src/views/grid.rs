//! The icon view: cells in as many columns as fit, of which only the rows on screen are drawn.

use std::time::Duration;

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::components::scrollbar::list_overlay;

use crate::state::settings::{ICON_SIZE_RANGE, ICON_SIZE_STEP};
use crate::state::tab::Row;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    CELL_GAP_X, CELL_GAP_Y, CELL_NAME_ROOM, CELL_SIDE_ROOM, CELL_TEXT_SIZE, GRID_PADDING_X,
    GRID_PADDING_Y, RADIUS_MD,
};

use super::item_icon::item_icon;
use super::root::AppView;

/// The most lines of one event of the wheel that count, which is a notch: Windows can be set to
/// scroll a whole page with each one.
const MAX_LINES: f32 = 3.0;
/// What a trackpad moves for one line of a wheel, in pixels.
const LINE: f32 = 20.0;
/// The size is saved when the wheel stops for this long.
const SAVE_PAUSE: Duration = Duration::from_millis(500);

/// The lines the wheel moved, up being positive.
fn wheel_lines(delta: ScrollDelta) -> f32 {
    let lines = match delta {
        ScrollDelta::Lines(lines) => lines.y,
        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / LINE,
    };
    lines.clamp(-MAX_LINES, MAX_LINES)
}

/// The size of the icons after `lines` of the wheel, one step each, and the part of a line left
/// for the next event.
fn zoomed(icon: f32, lines: f32) -> (f32, f32) {
    let steps = lines.trunc();
    let size =
        (icon + steps * ICON_SIZE_STEP).clamp(*ICON_SIZE_RANGE.start(), *ICON_SIZE_RANGE.end());
    (size, lines - steps)
}

/// The cells of a size of icon, to keep an item in its place when the size changes.
struct Cells {
    columns: usize,
    width: f32,
    height: f32,
}

impl Cells {
    fn new(view_width: f32, icon: f32) -> Self {
        let cell = icon + CELL_SIDE_ROOM;
        Self {
            columns: columns(view_width, cell),
            width: cell + CELL_GAP_X,
            height: icon + CELL_NAME_ROOM + CELL_GAP_Y,
        }
    }

    /// The item at a point of what scrolls, or the nearest one, and how far down its line the
    /// point is, from 0 to 1.
    fn at(&self, point: Point<f32>, count: usize) -> (usize, f32) {
        let column = ((point.x - GRID_PADDING_X) / self.width).max(0.0) as usize;
        let lines = ((point.y - GRID_PADDING_Y) / self.height).max(0.0);
        let index = lines as usize * self.columns + column.min(self.columns - 1);
        (index.min(count.saturating_sub(1)), lines.fract())
    }

    /// Where that part of the line of an item is.
    fn y(&self, index: usize, part: f32) -> f32 {
        GRID_PADDING_Y + ((index / self.columns) as f32 + part) * self.height
    }
}

/// How many cells of `cell` fit in `width`.
fn columns(width: f32, cell: f32) -> usize {
    let room = width - 2.0 * GRID_PADDING_X + CELL_GAP_X;
    ((room / (cell + CELL_GAP_X)) as usize).max(1)
}

impl AppView {
    pub(super) fn render_grid(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.palette();
        let icon = self.settings.icon_size;
        let cell = icon + CELL_SIDE_ROOM;
        let columns = columns(self.content_width(window), cell);
        self.grid_columns.set(columns);
        let rows = self.tab().state.rows();
        let scroll = self.tab().scroll.clone();
        let list = uniform_list(
            ("grid", self.tab().state.id),
            rows.len().div_ceil(columns),
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                let items = view.tab().state.rows();
                range
                    .map(|line| {
                        let start = line * columns;
                        let end = (start + columns).min(items.len());
                        h_flex()
                            .items_start()
                            .px(px(GRID_PADDING_X))
                            .pb(px(CELL_GAP_Y))
                            .gap(px(CELL_GAP_X))
                            .children(
                                items
                                    .get(start..end)
                                    .unwrap_or_default()
                                    .iter()
                                    .map(|item| view.render_cell(item, cell, icon, cx)),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&scroll)
        .size_full()
        .py(px(GRID_PADDING_Y));
        div()
            .relative()
            .size_full()
            .child(list)
            .child(list_overlay(&scroll, "grid-scrollbar", &palette))
            // Above the list, to get the wheel before it scrolls. It lets everything else through.
            .child(div().absolute().inset_0().on_scroll(cx.listener(
                |this, event: &ScrollEvent, window, cx| {
                    if event.modifiers.secondary(cx) {
                        cx.stop_propagation();
                        this.zoom_icons(event, window, cx);
                    }
                },
            )))
    }

    /// Changes the size of the icons with the wheel. The item under the pointer stays there.
    fn zoom_icons(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The rectangle that selects is in the coordinates of this size.
        if self.band.is_some() {
            return;
        }
        let old = self.settings.icon_size;
        let (icon, rest) = zoomed(old, self.icon_wheel + wheel_lines(event.delta));
        self.icon_wheel = rest;
        if icon == old {
            return;
        }
        let width = self.content_width(window);
        let count = self.tab().state.rows().len();
        let (index, part) = Cells::new(width, old).at(self.band_point(event.position), count);
        let y = Cells::new(width, icon).y(index, part);
        {
            let scroll = self.tab().scroll.0.borrow();
            let handle = &scroll.base_handle;
            let pointer = f32::from(event.position.y - handle.bounds().origin.y);
            // The list itself keeps it from going past the end.
            handle.set_offset(point(handle.offset().x, px((pointer - y).min(0.0))));
        }
        self.settings.icon_size = icon;
        self.icon_slider
            .update(cx, |slider, cx| slider.set_value(icon, window, cx));
        self.icon_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_PAUSE).await;
            this.update(cx, |this, cx| this.save_settings(cx)).ok();
        }));
        cx.notify();
    }

    fn render_cell(
        &mut self,
        row: &Row,
        width: f32,
        icon: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entry = &row.entry;
        let palette = cx.palette();
        let selected = self.tab().state.selection.contains(&entry.path);
        let picture = self.thumbnail(entry, cx);
        let style = self.icon_style(icon, cx);
        let drawing = item_icon(entry, self.glyph(&entry.path), picture, &style);
        let hover = palette.hover;
        let name = self.item_name(entry, cx);
        let item = v_flex()
            .id(ElementId::Name(
                entry.path.to_string_lossy().into_owned().into(),
            ))
            .flex_none()
            .w(px(width))
            .h(px(icon + CELL_NAME_ROOM))
            .px(px(6.0))
            .pt(px(8.0))
            .gap(px(8.0))
            .items_center()
            .rounded(px(RADIUS_MD))
            .text_size(px(CELL_TEXT_SIZE))
            .line_height(px(CELL_TEXT_SIZE * 1.25))
            .text_center()
            .map(|cell| match selected {
                true => cell
                    .bg(palette.accent_subtle)
                    .text_color(palette.accent_text),
                false => cell.hover(move |style| style.bg(hover)),
            })
            .child(
                div()
                    .flex_none()
                    .h(px(icon * 0.92))
                    .flex()
                    .items_end()
                    .justify_center()
                    .child(drawing),
            )
            .child(name);
        self.interactive(item, entry, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{ScrollDelta, point, px};

    use super::{Cells, columns, wheel_lines, zoomed};

    #[test]
    fn the_design_window_has_seven_columns() {
        // 1200 px with a side bar of 216, and cells of 124.
        assert_eq!(columns(984.0, 124.0), 7);
        assert_eq!(columns(40.0, 124.0), 1, "never zero");
    }
    #[test]
    fn a_notch_of_the_wheel_is_three_steps() {
        let notch = wheel_lines(ScrollDelta::Lines(point(0.0, 3.0)));
        assert_eq!(zoomed(68.0, notch), (80.0, 0.0));
        assert_eq!(zoomed(68.0, -notch), (56.0, 0.0));
        assert_eq!(zoomed(156.0, notch).0, 160.0, "never past the slider");
        assert_eq!(zoomed(44.0, -notch).0, 40.0);
        let page = wheel_lines(ScrollDelta::Lines(point(0.0, 4_294_967_295.0)));
        assert_eq!(page, notch, "Windows set to scroll by pages");
    }

    #[test]
    fn a_trackpad_adds_up_to_a_step() {
        let little = wheel_lines(ScrollDelta::Pixels(point(px(0.0), px(10.0))));
        let (size, rest) = zoomed(68.0, little);
        assert_eq!((size, rest), (68.0, 0.5));
        assert_eq!(zoomed(size, rest + little), (72.0, 0.0));
    }

    #[test]
    fn the_item_under_the_pointer_is_found_again_at_another_size() {
        let (small, large) = (Cells::new(984.0, 68.0), Cells::new(984.0, 160.0));
        assert!(large.columns < small.columns);
        for index in [0, 5, 400, 999] {
            let column = (index % small.columns) as f32;
            let inside = point(
                20.0 + super::GRID_PADDING_X + column * small.width,
                small.y(index, 0.5),
            );
            let (found, part) = small.at(inside, 1000);
            assert_eq!(found, index);
            assert!((part - 0.5).abs() < 0.01);
            let line = (large.y(found, part) - super::GRID_PADDING_Y) / large.height;
            assert_eq!(line as usize, index / large.columns);
        }
        // Below the last item, the last one.
        assert_eq!(small.at(point(30.0, 90_000.0), 10).0, 9);
    }
}
