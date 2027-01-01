//! `AppView`: the state of the window, and its frame (title bar, side bar, tabs, content and
//! status bar).

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use horreo_core::ServerAddress;
use horreo_core::choose::Question;
use horreo_fs::places::{self, UserFolder, Volume};
use horreo_fs::trash_bin::Trashed;
use horreo_fs::watch::FolderWatcher;
use horreo_net::Credentials;
use telaio_app::update::Updater;
use telaio_app::window::WindowCorners as _;
use telaio_ui::components::{Splitter, SplitterDrag, WorkspaceSwitcherState};

use crate::actions::*;
use crate::state::columns::ListWidths;
use crate::state::launch::Target;
use crate::state::place::{Place, mounted_computer};
use crate::state::recents::{self, Recents};
use crate::state::settings::{Settings, ViewMode};
use crate::state::tab::Tab;
use crate::state::transfers::Transfers;
use crate::theme::PaletteExt;
use crate::theme::metrics::{SIDEBAR_WIDTH, SIDEBAR_WIDTH_MAX, SIDEBAR_WIDTH_MIN};

use super::band::Band;
use super::chooser::Chooser;
use super::find::Find;
use super::operations::{Clip, Rename, UndoStep};
use super::preview::Preview;
use super::settings::SettingsPage;
use super::sidebar::ServerRename;
use super::thumbnails::Thumbnails;

/// A tab with where it is scrolled to.
pub struct OpenTab {
    pub state: Tab,
    pub scroll: UniformListScrollHandle,
    pub find: Option<Find>,
}

/// The state of the window.
pub struct AppView {
    pub settings: Settings,
    pub(super) recents: Recents,
    pub(super) switcher: Entity<WorkspaceSwitcherState>,
    /// Never empty: closing the last one closes the window.
    pub(super) tabs: Vec<OpenTab>,
    pub(super) active: usize,
    pub(super) next_tab: u64,
    /// The focus of the files, where the keys of [`FILES`] work.
    pub(super) focus: FocusHandle,
    pub(super) user_folders: Vec<(UserFolder, PathBuf)>,
    pub(super) volumes: Vec<Volume>,
    /// The Linux distributions of WSL, on Windows.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(super) distributions: Vec<horreo_net::wsl::Distribution>,
    /// The shares that are connected.
    pub(super) connected: Vec<ServerAddress>,
    /// The users typed in this session, by server.
    pub(super) credentials: HashMap<String, Credentials>,
    pub(super) sidebar_width: f32,
    pub(super) resizing_sidebar: bool,
    pub(super) list_widths: ListWidths,
    /// The line of the header of the list being dragged.
    pub(super) resizing_list: Option<usize>,
    /// The columns of the column view whose width was changed, by folder.
    pub(super) column_widths: HashMap<PathBuf, f32>,
    pub(super) resizing_column: Option<PathBuf>,
    pub(super) sidebar_scroll: ScrollHandle,
    pub(super) watcher: FolderWatcher,
    pub(super) thumbnails: Thumbnails,
    /// The large picture or the text of the selected item.
    pub(super) preview: Option<Preview>,
    pub(super) preview_task: Option<Task<()>>,
    pub(super) columns_scroll: ScrollHandle,
    /// How many columns there were, and whether with the preview, when last drawn.
    pub(super) columns_shape: Cell<(usize, bool)>,
    pub(super) strip_scroll: ScrollHandle,
    /// The columns of the icon view when it was last drawn, for the arrow keys.
    pub(super) grid_columns: Cell<usize>,
    /// The next listing selects its first item: the right arrow went into a folder.
    pub(super) select_first: bool,
    /// What was typed to go to a file, and when: it starts again after a pause.
    pub(super) typed: (String, Option<Instant>),
    pub(super) icon_slider: Entity<telaio_ui::components::SliderState>,
    /// The part of a line of the wheel that has not changed the size of the icons yet.
    pub(super) icon_wheel: f32,
    /// Saves the size of the icons when the wheel stops.
    pub(super) icon_save: Option<Task<()>>,
    pub(super) updater: Entity<Updater>,
    pub(super) transfers: Transfers,
    pub(super) undo: Vec<UndoStep>,
    pub(super) clip: Option<Clip>,
    pub(super) rename: Option<Rename>,
    pub(super) server_rename: Option<ServerRename>,
    /// A new folder, whose name is typed as soon as it shows.
    pub(super) rename_when_listed: Option<PathBuf>,
    /// The rectangle that selects.
    pub(super) band: Option<Band>,
    /// The items under the pointer during a drag.
    pub(super) dragging: Vec<PathBuf>,
    /// What the trash holds, with where each item is kept.
    pub(super) trashed: Vec<(PathBuf, Trashed)>,
    /// The right button was pressed on an item, not on the empty part.
    pub(super) menu_on_item: bool,
    /// Where Fardo is, when it is installed: the menu extracts and compresses with it.
    pub(super) fardo: Option<PathBuf>,
    pub(super) settings_page: SettingsPage,
    /// Another program waits for the files that are chosen here.
    pub(super) chooser: Option<Chooser>,
    window: AnyWindowHandle,
    title: String,
    _activation: Subscription,
}

impl AppView {
    pub fn new(
        settings: Settings,
        targets: Vec<Target>,
        question: Option<Question>,
        show_whats_new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Disks come and go without a word.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.refresh_volumes(cx);
                this.look_for_fardo(cx);
                if this.tab().find.is_none() {
                    this.refresh_untold(cx);
                }
            }
        });
        let switcher = cx.new(|cx| WorkspaceSwitcherState::new(window, cx));
        cx.subscribe_in(&switcher, window, |view, _, event, window, cx| {
            view.switcher_event(event, window, cx)
        })
        .detach();
        let choosing = question.is_some();
        let chooser = question.map(|question| Chooser::new(question, window, cx));
        let mut view = Self {
            recents: recents::load(),
            switcher,
            tabs: Vec::new(),
            active: 0,
            next_tab: 0,
            focus,
            user_folders: places::user_folders(),
            volumes: Vec::new(),
            distributions: Vec::new(),
            connected: Vec::new(),
            credentials: HashMap::new(),
            sidebar_width: SIDEBAR_WIDTH,
            resizing_sidebar: false,
            list_widths: ListWidths::default(),
            resizing_list: None,
            column_widths: HashMap::new(),
            resizing_column: None,
            sidebar_scroll: ScrollHandle::new(),
            watcher: Self::new_watcher(cx),
            thumbnails: Thumbnails::default(),
            preview: None,
            preview_task: None,
            columns_scroll: ScrollHandle::new(),
            columns_shape: Cell::default(),
            strip_scroll: ScrollHandle::new(),
            grid_columns: Cell::new(1),
            select_first: false,
            typed: (String::new(), None),
            icon_slider: Self::new_icon_slider(settings.icon_size, window, cx),
            icon_wheel: 0.0,
            icon_save: None,
            updater: Self::new_updater(settings.check_updates && !choosing, cx),
            transfers: Transfers::default(),
            undo: Vec::new(),
            clip: None,
            rename: None,
            server_rename: None,
            rename_when_listed: None,
            band: None,
            dragging: Vec::new(),
            trashed: Vec::new(),
            menu_on_item: false,
            fardo: None,
            settings_page: SettingsPage::default(),
            chooser,
            window: window.window_handle(),
            title: String::new(),
            settings,
            _activation: activation,
        };
        view.refresh_volumes(cx);
        view.look_for_fardo(cx);
        // The one of the session may not have started, or not yet.
        if !choosing {
            cx.background_spawn(async { horreo_desktop::shortcut::ensure_listener() })
                .detach();
        }
        for target in targets {
            view.open_target(target, window, cx);
        }
        if view.tabs.is_empty() {
            view.open_tab(Self::home(), cx);
        }
        // Opening a tab already lists it.
        if view.active != 0 {
            view.active = 0;
            view.shown(cx);
        }
        if view.chooser.as_ref().is_some_and(Chooser::starts_in_name) {
            view.in_window(cx, |view, window, cx| {
                if let Some(chooser) = &view.chooser {
                    chooser.focus_name(window, cx);
                }
            });
        }
        if show_whats_new {
            view.in_window(cx, |view, window, cx| view.open_whats_new(window, cx));
        }
        view
    }

    /// The place a new window and a new tab start at.
    pub(super) fn home() -> Place {
        Place::Folder(dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")))
    }

    pub(super) fn tab(&self) -> &OpenTab {
        &self.tabs[self.active]
    }

    pub(super) fn tab_mut(&mut self) -> &mut OpenTab {
        &mut self.tabs[self.active]
    }

    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width
    }

    pub fn set_sidebar_width(&mut self, width: f32) {
        self.sidebar_width = width.clamp(SIDEBAR_WIDTH_MIN, SIDEBAR_WIDTH_MAX);
    }

    pub fn list_widths(&self) -> ListWidths {
        self.list_widths
    }

    pub fn set_list_widths(&mut self, widths: ListWidths) {
        self.list_widths = widths;
    }

    /// The name of a place in the tabs, the title and the status bar.
    pub(super) fn place_name(&self, place: &Place) -> String {
        match place {
            Place::Server(address) => self.settings.server_name(address),
            Place::Folder(path) if let Some(address) = mounted_computer(path) => {
                self.settings.server_name(&address)
            }
            _ => place.name(),
        }
    }

    /// Runs `run` with the window, for what comes back without it.
    pub(super) fn in_window(
        &self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (handle, weak) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = weak.update(cx, |view, cx| run(view, window, cx));
            });
        });
    }

    /// The width the files have, for the columns of the icon view.
    pub(super) fn content_width(&self, window: &Window) -> f32 {
        let paddings = window_paddings(window);
        let width = window.viewport_size().width - paddings.left - paddings.right;
        let sidebar = match self.settings.show_sidebar {
            true => self.sidebar_width,
            false => 0.0,
        };
        (f32::from(width) - sidebar).max(0.0)
    }

    /// Names the window after the place, for the task bar and the window switcher.
    fn update_title(&mut self, window: &mut Window) {
        let title = match &self.chooser {
            Some(chooser) => chooser.window_title(),
            None => self.place_name(self.tab().state.place()),
        };
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }

    pub(super) fn set_view(&mut self, view: ViewMode, cx: &mut Context<Self>) {
        self.tab_mut().state.set_view(view);
        self.settings.view = view;
        self.save_settings(cx);
        self.scroll_to_cursor();
        self.list_others(cx);
        self.sync_watcher();
        cx.notify();
    }

    /// Writes the settings in the background.
    pub(super) fn save_settings(&self, cx: &mut Context<Self>) {
        // The window of another program would undo what was changed meanwhile in the app.
        if self.chooser.is_some() {
            return;
        }
        let settings = self.settings.clone();
        cx.background_spawn(async move { crate::state::settings::save_settings(&settings) })
            .detach();
    }

    fn render_resize_handle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Splitter::new("sidebar-resize", Axis::Horizontal)
            .at(px(self.sidebar_width - 1.0))
            .dragging(self.resizing_sidebar)
            .on_press(cx.listener(|this, _, _, cx| {
                this.resizing_sidebar = true;
                cx.notify();
            }))
            .on_drag(cx.listener(|this, drag: &SplitterDrag, _, cx| {
                this.set_sidebar_width(f32::from(drag.offset));
                cx.notify();
            }))
            .on_release(cx.listener(|this, _, _, cx| {
                this.resizing_sidebar = false;
                cx.notify();
            }))
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        log::trace!("render AppView");
        self.thumbnails.next_frame();
        self.update_title(window);
        let palette = cx.palette();
        let sidebar = self.settings.show_sidebar;
        let title_bar = self.render_title_bar(window, cx);
        let tabs = (self.tabs.len() > 1).then(|| self.render_tabs(cx).into_any_element());
        let find = self.render_find_bar(window, cx);
        let content = self.render_content(window, cx);
        let status_bar = match &self.chooser {
            Some(chooser) => self.render_chooser(chooser, window, cx),
            None => self.render_status_bar(window, cx),
        };
        let main = h_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .when(sidebar, |row| row.child(self.render_sidebar(cx)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .children(tabs)
                    .children(find)
                    .child(content),
            )
            // Last, so the handle is above both sides of the line it straddles.
            .when(sidebar, |row| row.child(self.render_resize_handle(cx)));
        v_flex()
            .id("app")
            .key_context("App")
            .size_full()
            .bg(palette.bg)
            // Without it, the background shows its square corners behind the bars.
            .window_corners(window, cx)
            .text_color(palette.fg)
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &GoUp, _, cx| this.go_up(cx)))
            .on_action(cx.listener(|this, _: &GoHome, _, cx| this.go(Self::home(), cx)))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| {
                this.refresh_volumes(cx);
                this.refresh(cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(window, cx)))
            .on_action(
                cx.listener(|this, _: &CloseTab, window, cx| {
                    this.close_tab(this.active, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &NextTab, window, cx| this.cycle_tab(1, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousTab, window, cx| this.cycle_tab(-1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ViewIcons, _, cx| this.set_view(ViewMode::Icons, cx)))
            .on_action(cx.listener(|this, _: &ViewList, _, cx| this.set_view(ViewMode::List, cx)))
            .on_action(
                cx.listener(|this, _: &ViewColumns, _, cx| this.set_view(ViewMode::Columns, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ViewGallery, _, cx| this.set_view(ViewMode::Gallery, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleHidden, _, cx| this.toggle_hidden(cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &OpenSwitcher, window, cx| {
                this.switcher
                    .update(cx, |switcher, cx| switcher.toggle(window, cx));
            }))
            .on_action(cx.listener(|this, _: &CopyPath, window, cx| this.copy_path(window, cx)))
            .on_action(
                cx.listener(|this, _: &OpenTerminal, window, cx| this.open_terminal(window, cx)),
            )
            .on_action(cx.listener(|this, _: &NewFolder, window, cx| this.new_folder(window, cx)))
            .on_action(
                cx.listener(|this, _: &FindFiles, window, cx| this.find_files("", window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OpenSearch, window, cx| this.open_palette(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OpenShortcuts, window, cx| this.open_shortcuts(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ConnectToServer, window, cx| {
                this.open_connect(None, None, window, cx)
            }))
            .when(self.chooser.is_none(), |app| {
                app.on_action(cx.listener(|this, _: &NewWindow, _, _| this.new_window()))
                    .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                        this.check_for_updates(window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &ShowWhatsNew, window, cx| {
                        this.open_whats_new(window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                        this.open_settings(window, cx)
                    }))
            })
            .child(title_bar)
            .child(main)
            .child(status_bar)
    }
}
