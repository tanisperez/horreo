//! The files: the chosen view, or why there is nothing to show. The keys and the clicks every
//! view shares are here.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::Entry;
use rust_i18n::t;
use telaio_ui::components::{EmptyState, SecondaryButton};

use crate::actions::*;
use crate::state::format;
use crate::state::place::Place;
use crate::state::settings::ViewMode;
use crate::state::tab::{Listing, Opening};
use crate::theme::PaletteExt;
use crate::theme::folder::folder_colors;
use crate::theme::metrics::{OPENING_SPINNER_SIZE, RADIUS_SM, RENAME_HEIGHT, RENAME_PADDING};

use super::item_icon::{IconStyle, user_folder_icon};
use super::root::AppView;
use super::status_bar::is_network;

/// A pause this long while typing starts another name.
const TYPING_PAUSE: Duration = Duration::from_millis(900);

impl AppView {
    /// Renders the files of the active tab.
    pub(super) fn render_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = &self.tab().state;
        let content = match &tab.listing {
            Listing::Loading(opening) => self.render_opening(*opening, cx),
            Listing::Failed(message) => {
                let network = match tab.place() {
                    Place::Server(_) => true,
                    Place::Folder(path) => is_network(path),
                    Place::Trash => false,
                };
                let (title, icon) = match network {
                    true => (t!("content.server_failed"), IconName::WifiOff),
                    false => (t!("content.failed"), IconName::FolderX),
                };
                EmptyState::new(title)
                    .icon(icon)
                    .description(message.clone())
                    .action(
                        SecondaryButton::new("retry", t!("content.retry"))
                            .icon(IconName::RefreshCw)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    )
                    .into_any_element()
            }
            Listing::Ready if tab.rows().is_empty() => self.render_empty(),
            Listing::Ready => match tab.view {
                ViewMode::Icons => self.render_grid(window, cx).into_any_element(),
                ViewMode::List => self.render_list(window, cx).into_any_element(),
                ViewMode::Gallery => self.render_gallery(window, cx),
                // Drawn below, around whatever the place has.
                ViewMode::Columns => div().into_any_element(),
            },
        };
        let content = match self.tab().state.view {
            ViewMode::Columns if self.in_columns() => self.render_columns(content, window, cx),
            ViewMode::Columns
                if self.tab().state.listing == Listing::Ready
                    && !self.tab().state.rows().is_empty() =>
            {
                self.render_list(window, cx).into_any_element()
            }
            _ => content,
        };
        let view = cx.entity();
        let files = div()
            .id("files")
            // While a name is typed the keys are for the text.
            .when(self.rename.is_none(), |files| files.key_context(FILES))
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.start_band(event, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event, _, cx| this.move_band(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_band(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_band(cx)),
            )
            .overflow_hidden()
            // The side buttons of the mouse, as in a browser.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, _, cx| this.step(false, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| this.step(true, cx)),
            )
            .on_key_down(cx.listener(Self::type_to_select))
            .on_action(cx.listener(|this, _: &OpenItem, window, cx| this.open_selected(window, cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.tab_mut().state.select_all();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                if this.tab().find.is_some() {
                    this.close_find(window, cx);
                    return;
                }
                if this.chooser.is_some() {
                    this.cancel_choice(window, cx);
                    return;
                }
                this.tab_mut().state.selection.clear();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &MoveUp, _, cx| this.move_by(0, -1, false, cx)))
            .on_action(cx.listener(|this, _: &MoveDown, _, cx| this.move_by(0, 1, false, cx)))
            .on_action(cx.listener(|this, _: &MoveLeft, _, cx| this.move_by(-1, 0, false, cx)))
            .on_action(cx.listener(|this, _: &MoveRight, _, cx| this.move_by(1, 0, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendUp, _, cx| this.move_by(0, -1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendDown, _, cx| this.move_by(0, 1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendLeft, _, cx| this.move_by(-1, 0, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendRight, _, cx| this.move_by(1, 0, true, cx)))
            .on_action(cx.listener(|this, _: &MoveFirst, _, cx| this.move_to_end(false, cx)))
            .on_action(cx.listener(|this, _: &MoveLast, _, cx| this.move_to_end(true, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    this.focus.focus(window, cx);
                    if !std::mem::take(&mut this.menu_on_item) {
                        this.tab_mut().state.selection.clear();
                        cx.notify();
                    }
                }),
            )
            .on_action(
                cx.listener(|this, _: &RenameItem, window, cx| this.rename_selected(window, cx)),
            )
            .on_action(cx.listener(|this, _: &CutItems, _, cx| this.copy_items(true, cx)))
            .on_action(cx.listener(|this, _: &CopyItems, _, cx| this.copy_items(false, cx)))
            .on_action(cx.listener(|this, _: &PasteItems, window, cx| this.paste_items(window, cx)))
            .on_action(
                cx.listener(|this, _: &DuplicateItems, window, cx| {
                    this.duplicate_items(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &CompressItems, window, cx| this.compress_items(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TrashItems, window, cx| this.trash_selected(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &DeleteItems, window, cx| this.delete_selected(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RestoreItems, window, cx| this.restore_selected(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &EmptyTrash, window, cx| {
                    this.confirm_purge(true, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &QuickLook, window, cx| this.quick_look(window, cx)))
            .on_action(
                cx.listener(|this, _: &ShowProperties, window, cx| {
                    this.show_properties(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo_last(window, cx)))
            .child(content)
            .children(self.render_band(cx));
        let files = match self.tab().state.place().folder().map(Path::to_path_buf) {
            Some(folder) => self.drop_target(files, &folder, cx),
            None => files,
        };
        files
            .context_menu(move |menu, window, cx| Self::item_menu(&view, menu, window, cx))
            .into_any_element()
    }

    /// The place is opening. Animated, so it is only on screen while the place is read.
    fn render_opening(&self, opening: Opening, cx: &mut Context<Self>) -> AnyElement {
        let slow = match opening {
            Opening::Quiet => return div().size_full().into_any_element(),
            Opening::Shown => None,
            Opening::Slow(progress) => Some(progress),
        };
        let palette = cx.palette();
        let tab = &self.tab().state;
        let title = t!("content.opening", name = self.place_name(tab.place()));
        let title = match slow {
            None => div().text_color(palette.fg_muted),
            Some(_) => div().text_size(px(14.0)).font_semibold(),
        }
        .child(title);
        let count = slow
            .flatten()
            .map(|(read, total)| format::items_read(read, total));
        let cancel = (slow.is_some() && tab.can_go_back()).then(|| {
            SecondaryButton::new("cancel-opening", t!("common.cancel"))
                .on_click(cx.listener(|this, _, _, cx| this.step(false, cx)))
        });
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .text_center()
            .child(
                Spinner::new()
                    .icon(IconName::LoaderCircle)
                    .with_size(px(OPENING_SPINNER_SIZE))
                    .color(palette.accent_text),
            )
            .child(title)
            .children(count.map(|count| div().text_color(palette.fg_muted).child(count)))
            .children(cancel.map(|cancel| div().mt(px(4.0)).child(cancel)))
            .into_any_element()
    }

    fn render_empty(&self) -> AnyElement {
        if let Some((icon, title, detail)) = self.find_empty() {
            return EmptyState::new(title)
                .icon(icon)
                .description(detail)
                .into_any_element();
        }
        let (icon, title, description) = match self.tab().state.place() {
            Place::Trash => (
                IconName::Trash,
                t!("content.trash_empty"),
                t!("content.trash_empty_detail"),
            ),
            Place::Server(_) => (
                IconName::Server,
                t!("content.no_shares"),
                t!("content.no_shares_detail"),
            ),
            Place::Folder(_) => (
                IconName::FolderOpen,
                t!("content.empty"),
                t!("content.empty_detail"),
            ),
        };
        EmptyState::new(title)
            .icon(icon)
            .description(description)
            .into_any_element()
    }

    /// The style of the icons at `size`, in the colors of the theme.
    pub(super) fn icon_style(&self, size: f32, cx: &App) -> IconStyle {
        let theme = match self.settings.themed_folders {
            true => self.settings.color_theme,
            false => telaio_ui::ColorTheme::BlueMoon,
        };
        IconStyle {
            folder: folder_colors(theme, cx.theme().is_dark()),
            size,
        }
    }

    /// The symbol of a folder that is one of the user's standard ones.
    pub(super) fn glyph(&self, path: &Path) -> Option<IconName> {
        self.user_folders
            .iter()
            .find(|(_, folder)| folder == path)
            .map(|(folder, _)| user_folder_icon(*folder))
    }

    /// The right button on an item selects it, unless it already is, before the menu opens.
    pub(super) fn press_for_menu(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.menu_on_item = true;
        let tab = &mut self.tab_mut().state;
        if !tab.selection.contains(path) {
            tab.click(path, false, false);
            cx.notify();
        }
    }

    /// What every view gives its items: the clicks, the menu and the drag.
    pub(super) fn interactive(
        &self,
        element: Stateful<Div>,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (press, menu, click) = (entry.path.clone(), entry.path.clone(), entry.clone());
        let element = element
            .when(self.is_cut(&entry.path), |item| item.opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.press_item(&press, event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| this.press_for_menu(&menu, cx)),
            )
            .on_click(cx.listener(move |this, event, window, cx| {
                this.click_item(&click, event, window, cx)
            }));
        if self.tab().state.place().folder().is_none() {
            return element;
        }
        let element = self.draggable(element, entry, cx);
        match entry.is_folder() {
            true => self.drop_target(element, &entry.path, cx),
            false => element,
        }
    }

    /// The name of an item, or its field while it is renamed.
    pub(super) fn item_name(&self, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let Some(rename) = self.rename.as_ref().filter(|r| r.path == entry.path) else {
            return div()
                .w_full()
                .line_clamp(2)
                .text_ellipsis()
                .child(entry.name.clone())
                .into_any_element();
        };
        div()
            .id("rename")
            .w_full()
            .text_color(cx.palette().fg)
            // The clicks and the menu are the ones of the text.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    view.cancel_rename(window, cx);
                }
            }))
            .child(name_field(&rename.input, cx))
            .into_any_element()
    }

    /// The press of the mouse on an item. One that is already selected waits for the release, so
    /// several can be dragged.
    pub(super) fn press_item(
        &mut self,
        path: &Path,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        self.focus.focus(window, cx);
        let (toggle, extend) = (event.modifiers.secondary(cx), event.modifiers.shift);
        let tab = &mut self.tab_mut().state;
        if toggle || extend || !tab.selection.contains(path) {
            tab.click(path, toggle, extend);
            cx.notify();
        }
    }

    /// The click on an item: a double one opens it, a plain one leaves only it selected.
    pub(super) fn click_item(
        &mut self,
        entry: &Entry,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers();
        if event.click_count() == 2 {
            self.open_entry(entry, window, cx);
        } else if !modifiers.secondary(cx) && !modifiers.shift {
            // In the columns a folder opens with one click, beside the one it is in.
            if self.in_columns() && entry.is_folder() {
                self.go(Place::Folder(entry.path.clone()), cx);
                return;
            }
            self.tab_mut().state.click(&entry.path, false, false);
            cx.notify();
        }
    }

    /// Whether the columns are on screen: they need a path, which the trash and a search have not.
    fn in_columns(&self) -> bool {
        let tab = &self.tab().state;
        tab.view == ViewMode::Columns && tab.place().folder().is_some() && !tab.is_searching()
    }

    /// The arrows. In the list, left and right close and open folders.
    fn move_by(&mut self, x: isize, y: isize, extend: bool, cx: &mut Context<Self>) {
        let columns = self.grid_columns.get().max(1) as isize;
        let delta = match self.tab().state.view {
            ViewMode::Icons => x + y * columns,
            ViewMode::Gallery => x + y,
            ViewMode::Columns if x < 0 && self.in_columns() => {
                self.go_up(cx);
                return;
            }
            ViewMode::Columns if x > 0 && self.in_columns() => {
                let entries = self.tab().state.selected_entries();
                if let [entry] = entries.as_slice()
                    && entry.is_folder()
                {
                    self.go(Place::Folder(entry.path.clone()), cx);
                    self.select_first = true;
                }
                return;
            }
            ViewMode::List if x != 0 => {
                self.expand_cursor(x > 0, cx);
                return;
            }
            ViewMode::List | ViewMode::Columns => y,
        };
        self.tab_mut().state.move_cursor(delta, extend);
        self.scroll_to_cursor();
        cx.notify();
    }

    fn move_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let count = self.tab().state.rows().len() as isize;
        let delta = if last { count } else { -count };
        self.tab_mut().state.move_cursor(delta, false);
        self.scroll_to_cursor();
        cx.notify();
    }

    /// Typing goes to the item whose name starts so.
    fn type_to_select(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if self.rename.is_some() || modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let Some(text) = keystroke.key_char.as_deref() else {
            return;
        };
        if text.chars().any(char::is_control) || (text == " " && self.typed.0.is_empty()) {
            return;
        }
        let now = Instant::now();
        let fresh = self
            .typed
            .1
            .is_none_or(|last| now.duration_since(last) > TYPING_PAUSE);
        if fresh {
            self.typed.0.clear();
        }
        self.typed.0.push_str(text);
        self.typed.1 = Some(now);
        let typed = self.typed.0.clone();
        let tab = &mut self.tab_mut().state;
        if let Some(index) = tab.find_by_prefix(&typed) {
            let path = tab.rows()[index].entry.path.clone();
            tab.click(&path, false, false);
            self.scroll_to_cursor();
            cx.notify();
        }
        cx.stop_propagation();
    }
}

/// The field where a name is typed, with the text of the names around it.
pub(super) fn name_field(input: &Entity<InputState>, cx: &App) -> Input {
    Input::new(input)
        .w_full()
        .h(px(RENAME_HEIGHT))
        .py_0()
        .px(px(RENAME_PADDING))
        .rounded(px(RADIUS_SM))
        .text_size(cx.theme().font_size)
}
