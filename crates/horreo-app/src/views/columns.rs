//! The column view: one column per folder from the start of the path to the place, and the
//! selected file at the end.

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::Entry;

use crate::state::place::Place;
use crate::state::tab::Listing;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    COLUMN_PADDING, COLUMN_ROW_HEIGHT, COLUMN_WIDTH, LIST_CHEVRON, LIST_ICON, PREVIEW_HEIGHT,
    PREVIEW_PADDING, PREVIEW_WIDTH_MIN, RADIUS_SM,
};

use super::item_icon::item_icon;
use super::root::AppView;

impl AppView {
    /// The folders before the place, one column each. Empty in the other views.
    pub(super) fn column_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .place_crumbs()
            .into_iter()
            .map(|crumb| crumb.path)
            .collect();
        folders.pop();
        folders
    }

    pub(super) fn render_columns(
        &mut self,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folders = self.column_folders();
        let place = self.tab().state.place().folder().map(Path::to_path_buf);
        let mut columns: Vec<AnyElement> = Vec::new();
        for (index, folder) in folders.iter().enumerate() {
            // The next folder of the path is the one open in this column.
            let open = folders.get(index + 1).or(place.as_ref()).cloned();
            columns.push(self.render_parent_column(index, folder.clone(), open, cx));
        }
        columns.push(match self.tab().state.listing {
            Listing::Ready if !self.tab().state.rows().is_empty() => self.render_last_column(cx),
            // Empty, or it could not be read: the message takes a column.
            _ => div()
                .flex_none()
                .w(px(COLUMN_WIDTH * 1.4))
                .h_full()
                .child(content)
                .into_any_element(),
        });
        let width = self.content_width(window) - columns.len() as f32 * COLUMN_WIDTH;
        let count = columns.len();
        let preview = self.render_column_preview(width.max(PREVIEW_WIDTH_MIN), cx);
        // The end is what to see when a column or the preview comes in.
        let shape = (count, preview.is_some());
        if self.columns_shape.replace(shape) != shape {
            cx.on_next_frame(window, |view, _, cx| {
                view.scroll_columns_to_end();
                cx.notify();
            });
        }
        h_flex()
            .id("columns")
            .size_full()
            .items_stretch()
            .overflow_x_scroll()
            .track_scroll(&self.columns_scroll)
            .children(columns)
            .children(preview)
            .into_any_element()
    }

    /// A folder of the path. Its items go to their place with one click.
    fn render_parent_column(
        &self,
        index: usize,
        folder: PathBuf,
        open: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self.tab().state.folder(&folder).unwrap_or_default();
        let list = uniform_list(
            ("column", index),
            rows.len(),
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                rows.get(range)
                    .unwrap_or_default()
                    .iter()
                    .map(|entry| {
                        let is_open = open.as_ref() == Some(&entry.path);
                        let row = view.column_row(entry, is_open, false, cx);
                        let click = entry.clone();
                        row.on_click(cx.listener(move |this, _, window, cx| {
                            this.open_from_column(&click, cx);
                            this.focus.focus(window, cx);
                        }))
                        .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        );
        column_frame(cx).child(list.size_full()).into_any_element()
    }

    /// The items of the place, where the selection is.
    fn render_last_column(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.tab().state.rows();
        let scroll = self.tab().scroll.clone();
        let list = uniform_list(
            ("last-column", self.tab().state.id),
            rows.len(),
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                rows.get(range)
                    .unwrap_or_default()
                    .iter()
                    .map(|row| {
                        let selected = view.tab().state.selection.contains(&row.entry.path);
                        let element = view.column_row(&row.entry, false, selected, cx);
                        view.interactive(element, &row.entry, cx).into_any_element()
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&scroll);
        column_frame(cx).child(list.size_full()).into_any_element()
    }

    fn column_row(
        &mut self,
        entry: &Entry,
        open: bool,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let palette = cx.palette();
        let picture = self.thumbnail(entry, cx);
        let style = self.icon_style(LIST_ICON, cx);
        let (hover, pressed) = (palette.hover, palette.pressed);
        let name = match self.rename.as_ref().is_some_and(|r| r.path == entry.path) {
            true => self.item_name(entry, cx),
            false => div()
                .truncate()
                .child(entry.name.clone())
                .into_any_element(),
        };
        h_flex()
            .id(ElementId::Name(
                entry.path.to_string_lossy().into_owned().into(),
            ))
            .w_full()
            .h(px(COLUMN_ROW_HEIGHT))
            .pl(px(8.0))
            .pr(px(6.0))
            .gap(px(8.0))
            .items_center()
            .rounded(px(RADIUS_SM))
            .map(|row| match (selected, open) {
                (true, _) => row
                    .bg(palette.accent_subtle)
                    .text_color(palette.accent_text),
                (false, true) => row.bg(palette.hover),
                (false, false) => row
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed)),
            })
            .child(
                div()
                    .flex_none()
                    .w(px(LIST_ICON))
                    .flex()
                    .justify_center()
                    .child(item_icon(entry, None, picture, &style)),
            )
            .child(div().flex_1().min_w_0().child(name))
            .when(entry.is_folder(), |row| {
                row.child(
                    Icon::new(IconName::ChevronRight)
                        .flex_none()
                        .with_size(px(LIST_CHEVRON))
                        .text_color(palette.fg_muted),
                )
            })
    }

    /// A click on a column before the last: a folder opens there, a file is selected in its own.
    fn open_from_column(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        if entry.is_folder() {
            self.go(Place::Folder(entry.path.clone()), cx);
        } else if let Some(folder) = entry.path.parent() {
            self.go(Place::Folder(folder.to_path_buf()), cx);
            self.tab_mut()
                .state
                .select_when_listed(vec![entry.path.clone()]);
        }
    }

    fn render_column_preview(&mut self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let entries = self.tab().state.selected_entries();
        let [entry] = entries.as_slice() else {
            return None;
        };
        let inner = width - 2.0 * PREVIEW_PADDING;
        let preview = self.render_preview(entry, inner, PREVIEW_HEIGHT, cx);
        let facts = self.render_facts(entry, cx);
        Some(
            v_flex()
                .id("column-preview")
                .flex_none()
                .w(px(width))
                .h_full()
                .overflow_y_scroll()
                .p(px(PREVIEW_PADDING))
                .gap(px(16.0))
                .child(div().flex_none().flex().justify_center().child(preview))
                .child(facts)
                .into_any_element(),
        )
    }

    /// The last column and the preview are the ones to see after going to a place.
    pub(super) fn scroll_columns_to_end(&self) {
        let end = -self.columns_scroll.max_offset().x;
        self.columns_scroll.set_offset(point(end, px(0.0)));
    }
}

fn column_frame(cx: &App) -> Div {
    div()
        .flex_none()
        .w(px(COLUMN_WIDTH))
        .h_full()
        .p(px(COLUMN_PADDING))
        .border_r_1()
        .border_color(cx.palette().border)
}
