//! The icon view: cells in as many columns as fit, of which only the rows on screen are drawn.

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use telaio_ui::components::scrollbar::list_overlay;

use crate::state::tab::Row;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    CELL_GAP_X, CELL_GAP_Y, CELL_NAME_ROOM, CELL_SIDE_ROOM, CELL_TEXT_SIZE, GRID_PADDING_X,
    GRID_PADDING_Y, RADIUS_MD,
};

use super::item_icon::item_icon;
use super::root::AppView;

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
        div().relative().size_full().child(list).child(list_overlay(
            &scroll,
            "grid-scrollbar",
            &palette,
        ))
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
        let (press, click) = (entry.path.clone(), entry.clone());
        v_flex()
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
            .child(
                div()
                    .w_full()
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(entry.name.clone()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.press_item(&press, event, window, cx)
                }),
            )
            .on_click(cx.listener(move |this, event, window, cx| {
                this.click_item(&click, event, window, cx)
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::columns;

    #[test]
    fn the_design_window_has_seven_columns() {
        // 1200 px with a side bar of 216, and cells of 124.
        assert_eq!(columns(984.0, 124.0), 7);
        assert_eq!(columns(40.0, 124.0), 1, "never zero");
    }
}
