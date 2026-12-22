//! The gallery: the item under the cursor as large as it fits, its details beside it and the
//! others in a strip below, of which only the ones on screen are drawn.

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::PaletteExt;
use crate::theme::metrics::{
    GALLERY_CELL, GALLERY_CELL_GAP, GALLERY_ICON, GALLERY_INFO_WIDTH, GALLERY_PADDING,
    GALLERY_STRIP_HEIGHT, GALLERY_STRIP_PADDING, RADIUS_MD, STATUS_BAR_HEIGHT, TITLE_BAR_HEIGHT,
};

use super::item_icon::item_icon;
use super::root::AppView;

/// Narrowest view with the details beside the picture.
const INFO_MIN: f32 = 720.0;
/// Where each item starts after the one before.
const STEP: f32 = GALLERY_CELL + GALLERY_CELL_GAP;

/// The items of a strip `width` wide scrolled `offset`, with one more at each side.
fn on_screen(offset: f32, width: f32, count: usize) -> std::ops::Range<usize> {
    let first = ((offset - GALLERY_STRIP_PADDING) / STEP).floor().max(1.0) as usize - 1;
    let last = ((offset + width) / STEP).ceil().max(0.0) as usize + 1;
    first.min(count)..last.min(count)
}

impl AppView {
    pub(super) fn render_gallery(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.palette();
        let rows = self.tab().state.rows();
        let current = self.tab().state.cursor().unwrap_or(0).min(rows.len() - 1);
        let entry = rows[current].entry.clone();
        let full = self.content_width(window);
        let info = full >= INFO_MIN;
        let width = full - if info { GALLERY_INFO_WIDTH } else { 0.0 };
        let paddings = window_paddings(window);
        let chrome = TITLE_BAR_HEIGHT
            + STATUS_BAR_HEIGHT
            + GALLERY_STRIP_HEIGHT
            + if self.tabs.len() > 1 { 36.0 } else { 0.0 };
        let window_height = window.viewport_size().height - paddings.top - paddings.bottom;
        let height = (f32::from(window_height) - chrome - 2.0 * GALLERY_PADDING).max(80.0);
        let picture = self.render_preview(
            &entry,
            (width - 2.0 * GALLERY_PADDING).max(80.0),
            height,
            cx,
        );
        let facts = info.then(|| self.render_facts(&entry, cx));
        h_flex()
            .size_full()
            .items_stretch()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(picture),
                    )
                    .child(self.render_strip(width, current, cx)),
            )
            .children(facts.map(|facts| {
                div()
                    .id("gallery-info")
                    .flex_none()
                    .w(px(GALLERY_INFO_WIDTH))
                    .h_full()
                    .overflow_y_scroll()
                    .border_l_1()
                    .border_color(palette.border)
                    .px(px(18.0))
                    .py(px(20.0))
                    .child(facts)
            }))
            .into_any_element()
    }

    fn render_strip(
        &mut self,
        width: f32,
        current: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.palette();
        let rows = self.tab().state.rows();
        let offset = -f32::from(self.strip_scroll.offset().x);
        let style = self.icon_style(GALLERY_ICON, cx);
        let cells: Vec<AnyElement> = on_screen(offset, width, rows.len())
            .map(|index| {
                let entry = &rows[index].entry;
                let selected = index == current;
                let picture = self.thumbnail(entry, cx);
                let hover = palette.hover;
                let cell = div()
                    .id(("gallery-item", index))
                    .absolute()
                    .left(px(GALLERY_STRIP_PADDING + index as f32 * STEP))
                    .top_0()
                    .size(px(GALLERY_CELL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(RADIUS_MD))
                    .border_2()
                    .border_color(transparent_black())
                    .map(|cell| match selected {
                        true => cell.border_color(palette.accent).bg(palette.accent_subtle),
                        false => cell.hover(move |style| style.bg(hover)),
                    })
                    .child(item_icon(entry, None, picture, &style));
                self.interactive(cell, entry, cx).into_any_element()
            })
            .collect();
        div()
            .id("gallery-strip")
            .flex_none()
            .w_full()
            .h(px(GALLERY_STRIP_HEIGHT))
            .border_t_1()
            .border_color(palette.border)
            .overflow_x_scroll()
            .track_scroll(&self.strip_scroll)
            .child(
                div()
                    .relative()
                    .mt(px((GALLERY_STRIP_HEIGHT - GALLERY_CELL) / 2.0))
                    .h(px(GALLERY_CELL))
                    .w(px(rows.len() as f32 * STEP + 2.0 * GALLERY_STRIP_PADDING))
                    .children(cells),
            )
    }

    /// Brings an item of the strip into view.
    pub(super) fn scroll_strip_to(&self, index: usize) {
        let width = f32::from(self.strip_scroll.bounds().size.width);
        let offset = -f32::from(self.strip_scroll.offset().x);
        let start = index as f32 * STEP;
        let end = start + STEP + 2.0 * GALLERY_STRIP_PADDING;
        let target = if start < offset {
            start
        } else if end > offset + width {
            end - width
        } else {
            return;
        };
        self.strip_scroll
            .set_offset(point(px(-target.max(0.0)), px(0.0)));
    }
}

#[cfg(test)]
mod tests {
    use super::on_screen;

    #[test]
    fn only_the_items_on_screen_are_drawn() {
        assert_eq!(on_screen(0.0, 900.0, 5), 0..5);
        let far = on_screen(9000.0, 900.0, 100_000);
        assert!(far.len() < 16, "{far:?}");
        assert!(far.start > 80);
        assert_eq!(on_screen(0.0, 900.0, 0), 0..0);
    }
}
