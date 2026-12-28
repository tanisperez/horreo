//! The column view: one column per folder from the start of the path to the place, and the
//! selected file at the end.

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::Entry;
use telaio_ui::components::{Splitter, SplitterDrag};

use crate::state::place::Place;
use crate::state::tab::Listing;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    COLUMN_PADDING, COLUMN_ROW_HEIGHT, COLUMN_WIDTH, COLUMN_WIDTH_MAX, COLUMN_WIDTH_MIN,
    LIST_CHEVRON, LIST_ICON, PREVIEW_HEIGHT, PREVIEW_PADDING, PREVIEW_WIDTH_MIN, RADIUS_SM,
};

use super::item_icon::item_icon;
use super::root::AppView;

/// The room around the name in a row.
const ROW_START: f32 = 8.0;
const ROW_GAP: f32 = 8.0;
const ROW_END: f32 = 6.0;
/// How many names are measured to fit a column.
const MEASURED_NAMES: usize = 200;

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
            // It opens in the column it will fill.
            Listing::Loading(_) => div()
                .flex_none()
                .w(px(place
                    .as_deref()
                    .map_or(COLUMN_WIDTH, |place| self.column_width(place))))
                .h_full()
                .child(content)
                .into_any_element(),
            // Empty, or it could not be read: the message takes a column.
            _ => div()
                .flex_none()
                .w(px(COLUMN_WIDTH * 1.4))
                .h_full()
                .child(content)
                .into_any_element(),
        });
        // Where each column ends. The one with a message has no line to drag.
        let mut ends: Vec<(PathBuf, f32)> = Vec::new();
        let mut end = 0.0;
        for folder in folders.iter().chain(place.as_ref()) {
            end += self.column_width(folder);
            ends.push((folder.clone(), end));
        }
        let width = self.content_width(window) - end;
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
            .children(
                ends.into_iter()
                    .enumerate()
                    .map(|(index, (folder, end))| self.render_column_line(index, folder, end, cx)),
            )
            .into_any_element()
    }

    fn column_width(&self, folder: &Path) -> f32 {
        self.column_widths
            .get(folder)
            .copied()
            .unwrap_or(COLUMN_WIDTH)
    }

    /// The line at the end of a column. Dragging it changes the width of that one, and a double
    /// click makes the longest name fit.
    fn render_column_line(
        &self,
        index: usize,
        folder: PathBuf,
        end: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = end - self.column_width(&folder);
        let dragged = folder.clone();
        Splitter::new(("column-line", index), Axis::Horizontal)
            .at(px(end - 1.0))
            .dragging(self.resizing_column.as_ref() == Some(&folder))
            .on_press(
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    match event.click_count {
                        2 => {
                            let width = view.fitted_column(&folder, window, cx);
                            view.column_widths.insert(folder.clone(), width);
                        }
                        _ => view.resizing_column = Some(folder.clone()),
                    }
                    cx.notify();
                }),
            )
            .on_drag(cx.listener(move |view, drag: &SplitterDrag, _, cx| {
                let width = (f32::from(drag.offset) - start)
                    .round()
                    .clamp(COLUMN_WIDTH_MIN, COLUMN_WIDTH_MAX);
                view.column_widths.insert(dragged.clone(), width);
                cx.notify();
            }))
            .on_release(cx.listener(|view, _, _, cx| {
                view.resizing_column = None;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The width of a column where its longest name fits.
    fn fitted_column(&self, folder: &Path, window: &Window, cx: &App) -> f32 {
        let tab = &self.tab().state;
        let mut names: Vec<(String, bool)> = match tab.place().folder() == Some(folder) {
            true => tab
                .rows()
                .iter()
                .map(|row| (row.entry.name.clone(), row.entry.is_folder()))
                .collect(),
            false => tab
                .folder(folder)
                .unwrap_or_default()
                .iter()
                .map(|entry| (entry.name.clone(), entry.is_folder()))
                .collect(),
        };
        // Only the ones with more letters can be the widest: measuring thousands takes a while.
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.chars().count()));
        names.truncate(MEASURED_NAMES);
        let theme = cx.theme();
        let (font, size) = (font(theme.font_family.clone()), theme.font_size);
        let widest = names
            .into_iter()
            .map(|(name, is_folder)| {
                let run = TextRun {
                    len: name.len(),
                    font: font.clone(),
                    color: theme.foreground,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let text = window
                    .text_system()
                    .shape_line(name.into(), size, &[run], None);
                let arrow = if is_folder {
                    LIST_CHEVRON + ROW_GAP
                } else {
                    0.0
                };
                f32::from(text.width) + arrow
            })
            .fold(0.0, f32::max);
        // One more pixel: the text is cut when it measures a fraction more than its room.
        let around = 2.0 * COLUMN_PADDING + ROW_START + LIST_ICON + ROW_GAP + ROW_END + 2.0;
        (widest + around)
            .ceil()
            .clamp(COLUMN_WIDTH_MIN, COLUMN_WIDTH_MAX)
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
        let width = self.column_width(&folder);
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
        column_frame(width, cx)
            .child(list.size_full())
            .into_any_element()
    }

    /// The items of the place, where the selection is.
    fn render_last_column(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.tab().state.rows();
        let scroll = self.tab().scroll.clone();
        let folder = self.tab().state.place().folder();
        let width = folder.map_or(COLUMN_WIDTH, |folder| self.column_width(folder));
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
        column_frame(width, cx)
            .child(list.size_full())
            .into_any_element()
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
            .pl(px(ROW_START))
            .pr(px(ROW_END))
            .gap(px(ROW_GAP))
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

fn column_frame(width: f32, cx: &App) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .h_full()
        .p(px(COLUMN_PADDING))
        .border_r_1()
        .border_color(cx.palette().border)
}
