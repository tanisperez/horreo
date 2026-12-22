//! The list view: a sortable header and one row per item, with folders that open in place.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::{SortKey, SortOrder};
use rust_i18n::t;
use telaio_ui::Palette;
use telaio_ui::components::scrollbar::list_overlay;
use telaio_ui::components::{Splitter, SplitterDrag};

use crate::state::columns::{ListColumn, ListWidths};
use crate::state::format;
use crate::state::settings::ViewMode;
use crate::state::tab::Row;
use crate::theme::PaletteExt;
use crate::theme::metrics::{
    LIST_CELL_PADDING, LIST_CHEVRON, LIST_DATE_MIN, LIST_HEADER_HEIGHT, LIST_ICON, LIST_INDENT,
    LIST_KIND_MIN, LIST_LINE_INSET, LIST_PADDING, LIST_ROW_HEIGHT, RADIUS_SM, SCROLLBAR_GUTTER,
    TABLE_SORT_ICON_SIZE,
};

use super::item_icon::item_icon;
use super::root::AppView;

/// The columns after the name that fit, and how wide they are.
#[derive(Clone)]
struct Columns {
    shown: Rc<[ListColumn]>,
    widths: ListWidths,
    /// The room of the rows, with the name.
    room: f32,
}

impl AppView {
    pub(super) fn render_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.palette();
        let width = self.content_width(window);
        let finding = self.tab().find.is_some();
        let shown: Rc<[ListColumn]> = [
            (ListColumn::Folder, finding),
            (ListColumn::Date, width >= LIST_DATE_MIN),
            (ListColumn::Size, true),
            (ListColumn::Kind, width >= LIST_KIND_MIN && !finding),
        ]
        .into_iter()
        .filter_map(|(column, fits)| fits.then_some(column))
        .collect();
        let room = width - LIST_PADDING - SCROLLBAR_GUTTER;
        let columns = Columns {
            widths: self.list_widths.fitted(&shown, room),
            shown,
            room,
        };
        let header = self.render_header(&columns, &palette, cx);
        let count = self.tab().state.rows().len();
        let scroll = self.tab().scroll.clone();
        let list = uniform_list(
            ("list", self.tab().state.id),
            count,
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                let rows = view.tab().state.rows();
                rows.get(range)
                    .unwrap_or_default()
                    .iter()
                    .map(|row| view.render_row(row, &columns, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&scroll)
        .size_full()
        .pl(px(LIST_PADDING))
        .pr(px(SCROLLBAR_GUTTER));
        v_flex().size_full().child(header).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .child(list_overlay(&scroll, "list-scrollbar", &palette)),
        )
    }

    fn render_header(
        &self,
        columns: &Columns,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut header = h_flex()
            .relative()
            .flex_none()
            .h(px(LIST_HEADER_HEIGHT))
            .pl(px(LIST_PADDING))
            .pr(px(SCROLLBAR_GUTTER))
            .border_b_1()
            .border_color(palette.border)
            .text_size(px(11.5))
            .child(
                self.header_cell(SortKey::Name, palette, cx)
                    .flex_1()
                    .min_w_0(),
            );
        for column in columns.shown.iter() {
            let width = px(columns.widths.get(*column));
            header = header.child(match column {
                ListColumn::Folder => div()
                    .flex_none()
                    .w(width)
                    .px(px(LIST_CELL_PADDING))
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.fg_muted)
                    .child(t!("find.folder"))
                    .into_any_element(),
                ListColumn::Date => self
                    .header_cell(SortKey::Modified, palette, cx)
                    .w(width)
                    .into_any_element(),
                ListColumn::Size => self
                    .header_cell(SortKey::Size, palette, cx)
                    .justify_end()
                    .w(width)
                    .into_any_element(),
                ListColumn::Kind => self
                    .header_cell(SortKey::Kind, palette, cx)
                    .w(width)
                    .into_any_element(),
            });
        }
        header
            .child(self.render_header_lines(columns, cx))
            .into_any_element()
    }

    /// The lines between the columns, which can be dragged.
    fn render_header_lines(&self, columns: &Columns, cx: &mut Context<Self>) -> AnyElement {
        let lines = columns.widths.lines(&columns.shown, columns.room);
        div()
            .absolute()
            .left(px(LIST_PADDING))
            .w(px(columns.room))
            .top(px(LIST_LINE_INSET))
            .bottom(px(LIST_LINE_INSET))
            .children(lines.into_iter().enumerate().map(|(index, line)| {
                let (press, drag) = (columns.shown.clone(), columns.clone());
                div().absolute().inset_0().child(
                    Splitter::new(("list-line", index), Axis::Horizontal)
                        .line()
                        .at(px(line))
                        .dragging(self.resizing_list == Some(index))
                        .on_press(cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                            match event.click_count {
                                2 => view.list_widths.reset(&press, index),
                                _ => view.resizing_list = Some(index),
                            }
                            cx.notify();
                        }))
                        .on_drag(cx.listener(move |view, drag_to: &SplitterDrag, _, cx| {
                            view.list_widths = drag.widths.dragged(
                                &drag.shown,
                                index,
                                f32::from(drag_to.offset),
                                drag.room,
                            );
                            cx.notify();
                        }))
                        .on_release(cx.listener(|view, _, _, cx| {
                            view.resizing_list = None;
                            cx.notify();
                        })),
                )
            }))
            .into_any_element()
    }

    fn header_cell(
        &self,
        key: SortKey,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sorting = self.tab().state.sorting();
        let sorted = sorting.key == key;
        let hover = palette.fg;
        h_flex()
            .id(("sort", key as usize))
            .flex_none()
            .h_full()
            .px(px(LIST_CELL_PADDING))
            .gap(px(4.0))
            .items_center()
            .cursor_pointer()
            .font_weight(FontWeight::MEDIUM)
            .text_color(if sorted { palette.fg } else { palette.fg_muted })
            .hover(move |style| style.text_color(hover))
            .active(|style| style.opacity(0.7))
            .child(sort_label(key))
            .when(sorted, |cell| {
                let icon = match sorting.order {
                    SortOrder::Ascending => IconName::ChevronUp,
                    SortOrder::Descending => IconName::ChevronDown,
                };
                cell.child(Icon::new(icon).with_size(px(TABLE_SORT_ICON_SIZE)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_sorting(this.tab().state.sorting().toggled(key), cx)
            }))
    }

    fn render_row(&mut self, row: &Row, columns: &Columns, cx: &mut Context<Self>) -> AnyElement {
        let entry = &row.entry;
        let palette = cx.palette();
        let mono = cx.theme().mono_font_family.clone();
        let selected = self.tab().state.selection.contains(&entry.path);
        let picture = self.thumbnail(entry, cx);
        let style = self.icon_style(LIST_ICON, cx);
        let hover = palette.hover;
        let detail = if selected {
            palette.fg
        } else {
            palette.fg_muted
        };
        let cell = |width: f32| {
            div()
                .flex_none()
                .w(px(width))
                .px(px(LIST_CELL_PADDING))
                .truncate()
                .text_size(px(12.0))
                .text_color(detail)
        };
        let name = match self.rename.as_ref().is_some_and(|r| r.path == entry.path) {
            true => self.item_name(entry, cx),
            false => div()
                .truncate()
                .child(match self.found_name(entry, cx) {
                    Some(name) => name,
                    None => entry.name.clone().into_any_element(),
                })
                .into_any_element(),
        };
        let item = h_flex()
            .id(ElementId::Name(
                entry.path.to_string_lossy().into_owned().into(),
            ))
            .w_full()
            .h(px(LIST_ROW_HEIGHT))
            .items_center()
            .rounded(px(RADIUS_SM))
            .map(|line| match selected {
                true => line
                    .bg(palette.accent_subtle)
                    .text_color(palette.accent_text),
                false => line.hover(move |style| style.bg(hover)),
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .pl(px(LIST_CELL_PADDING + row.depth as f32 * LIST_INDENT))
                    .pr(px(LIST_CELL_PADDING))
                    .gap(px(7.0))
                    .items_center()
                    .child(self.render_chevron(row, cx))
                    .child(
                        div()
                            .flex_none()
                            .w(px(LIST_ICON))
                            .flex()
                            .justify_center()
                            .child(item_icon(entry, None, picture, &style)),
                    )
                    .child(div().flex_1().min_w_0().child(name)),
            )
            .children(columns.shown.iter().map(|column| {
                let cell = cell(columns.widths.get(*column));
                match column {
                    ListColumn::Folder => cell.child(self.found_folder(entry)),
                    ListColumn::Date => cell.child(format::date(entry.modified)),
                    ListColumn::Size => cell
                        .text_right()
                        .font_family(mono.clone())
                        .child(format::entry_size(entry)),
                    ListColumn::Kind => cell.child(format::kind(entry)),
                }
            }));
        self.interactive(item, entry, cx).into_any_element()
    }

    /// The arrow that opens a folder in place, or its room for a file.
    fn render_chevron(&self, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let room = div().flex_none().w(px(LIST_CHEVRON));
        if !row.entry.is_folder() || self.tab().state.is_searching() {
            return room.into_any_element();
        }
        let palette = cx.palette();
        let icon = match self.tab().state.is_expanded(&row.entry.path) {
            true => IconName::ChevronDown,
            false => IconName::ChevronRight,
        };
        let path = row.entry.path.clone();
        let hover = palette.hover;
        room.id("chevron")
            // Easier to hit than its drawing.
            .h(px(LIST_ROW_HEIGHT - 8.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.0))
            .text_color(palette.fg_muted)
            .hover(move |style| style.bg(hover))
            .active(|style| style.opacity(0.7))
            .child(Icon::new(icon).with_size(px(LIST_CHEVRON)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_expanded(path.clone(), cx);
            }))
            .into_any_element()
    }

    fn toggle_expanded(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if let Some(folder) = self.tab_mut().state.toggle_expanded(&folder) {
            self.list_folder(folder, cx);
        }
        self.sync_watcher();
        cx.notify();
    }

    /// Right opens the folder of the cursor, or goes inside it. Left closes it, or goes to the
    /// folder that holds it.
    pub(super) fn expand_cursor(&mut self, open: bool, cx: &mut Context<Self>) {
        let tab = &self.tab().state;
        let rows = tab.rows();
        let Some(index) = tab.cursor() else {
            return;
        };
        let row = &rows[index];
        let expanded = tab.is_expanded(&row.entry.path);
        let can_expand = tab.view == ViewMode::List && row.entry.is_folder() && !tab.is_searching();
        let target = match (open, expanded) {
            (true, false) if can_expand => {
                self.toggle_expanded(row.entry.path.clone(), cx);
                return;
            }
            (false, true) => {
                self.toggle_expanded(row.entry.path.clone(), cx);
                return;
            }
            (true, true) => rows.get(index + 1).filter(|next| next.depth > row.depth),
            (false, false) => rows[..index]
                .iter()
                .rev()
                .find(|above| above.depth < row.depth),
            (true, false) => None,
        };
        if let Some(target) = target {
            let path = target.entry.path.clone();
            self.tab_mut().state.click(&path, false, false);
            self.scroll_to_cursor();
            cx.notify();
        }
    }
}

/// The name of a column, also in the sort menu.
pub(super) fn sort_label(key: SortKey) -> String {
    match key {
        SortKey::Name => t!("sort.name"),
        SortKey::Modified => t!("sort.modified"),
        SortKey::Size => t!("sort.size"),
        SortKey::Kind => t!("sort.kind"),
    }
    .into_owned()
}
