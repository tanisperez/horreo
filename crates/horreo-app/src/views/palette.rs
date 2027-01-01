//! The palette (`Ctrl+K`): the files of the folder, the recent folders and the actions, ranked as
//! the user types. Finding under subfolders is its last file row, which starts a search.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem};
use gpui_kit::component::*;
use gpui_kit::*;
use horreo_core::Entry;
use horreo_core::crumbs::name_of;
use rust_i18n::t;
use telaio_ui::components::command_palette::fuzzy::{Match, rank_labels, rank_paths};
use telaio_ui::components::{
    CommandPalette, PaletteHandles, highlighted, icon_leading, palette_list, palette_row,
};

use crate::actions::*;
use crate::state::place::Place;

use super::item_icon::{IconStyle, item_icon};
use super::keys::hint;
use super::root::AppView;

/// The most files that show.
const MAX_FILES: usize = 30;
const ICON: f32 = 16.0;

/// An action that can be run by its name.
struct PaletteAction {
    label: String,
    icon: IconName,
    keys: Option<SharedString>,
    action: Box<dyn Action>,
}

/// The files that match what is typed, kept until it changes.
#[derive(Default)]
struct Ranked {
    query: Option<String>,
    files: Vec<Match>,
}

/// What a row does.
enum Chosen {
    Go(PathBuf),
    Open(Arc<Entry>),
    Find(String),
    Run(Box<dyn Action>),
}

impl AppView {
    fn commands(&self, cx: &App) -> Vec<PaletteAction> {
        let folder = self.tab().state.place().folder().is_some();
        let selected = !self.tab().state.selection.is_empty() && folder;
        let mut commands = Vec::new();
        // Another program waits for a file: the rest of the app is not there.
        let left_out: &[&dyn Action] = match self.chooser {
            Some(_) => &[&NewWindow, &OpenSettings, &ShowWhatsNew, &CheckForUpdates],
            None => &[],
        };
        let mut add = |label: String, icon, action: Box<dyn Action>| {
            if left_out.iter().any(|one| one.partial_eq(&*action)) {
                return;
            }
            let keys = hint(&*action, cx).map(SharedString::from);
            commands.push(PaletteAction {
                label,
                icon,
                keys,
                action,
            });
        };
        use IconName as I;
        let text = |key: &str| t!(key).into_owned();
        add(text("action.new_tab"), I::Plus, Box::new(NewTab));
        add(text("action.new_window"), I::AppWindow, Box::new(NewWindow));
        if folder {
            add(
                text("action.new_folder"),
                I::FolderPlus,
                Box::new(NewFolder),
            );
            add(text("action.find"), I::Search, Box::new(FindFiles));
            add(
                text("action.paste"),
                I::ClipboardPaste,
                Box::new(PasteItems),
            );
            add(
                text("action.terminal"),
                I::SquareTerminal,
                Box::new(OpenTerminal),
            );
            add(text("action.copy_path"), I::Copy, Box::new(CopyPath));
            add(text("action.properties"), I::Info, Box::new(ShowProperties));
        }
        if selected {
            add(text("action.quick_look"), I::Eye, Box::new(QuickLook));
            add(text("action.rename"), I::Pencil, Box::new(RenameItem));
            add(
                text("action.duplicate"),
                I::CopyPlus,
                Box::new(DuplicateItems),
            );
            add(
                text("action.compress"),
                I::FileArchive,
                Box::new(CompressItems),
            );
            add(text("action.trash"), I::Trash, Box::new(TrashItems));
        }
        if !self.undo.is_empty() {
            add(text("action.undo"), I::Undo2, Box::new(Undo));
        }
        add(text("view.icons"), I::LayoutGrid, Box::new(ViewIcons));
        add(text("view.list"), I::List, Box::new(ViewList));
        add(text("view.columns"), I::Columns3, Box::new(ViewColumns));
        add(
            text("view.gallery"),
            I::GalleryThumbnails,
            Box::new(ViewGallery),
        );
        add(text("action.show_hidden"), I::Eye, Box::new(ToggleHidden));
        add(
            text("action.sidebar"),
            I::PanelLeft,
            Box::new(ToggleSidebar),
        );
        add(text("action.go_home"), I::House, Box::new(GoHome));
        add(text("action.refresh"), I::RefreshCw, Box::new(Refresh));
        add(text("action.connect"), I::Server, Box::new(ConnectToServer));
        add(text("settings.title"), I::Settings, Box::new(OpenSettings));
        add(
            text("action.shortcuts"),
            I::Keyboard,
            Box::new(OpenShortcuts),
        );
        add(
            text("action.whats_new"),
            I::Sparkles,
            Box::new(ShowWhatsNew),
        );
        if self.updater.read(cx).enabled() {
            add(
                text("action.check_updates"),
                I::RefreshCw,
                Box::new(CheckForUpdates),
            );
        }
        commands
    }

    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let rows = self.tab().state.rows();
        let names: Rc<Vec<String>> =
            Rc::new(rows.iter().map(|row| row.entry.name.clone()).collect());
        let recents: Rc<Vec<(PathBuf, String)>> = Rc::new(
            self.recents
                .folders
                .iter()
                .filter(|folder| Some(folder.as_path()) != self.tab().state.place().folder())
                .map(|folder| (folder.clone(), Place::Folder(folder.clone()).name()))
                .collect(),
        );
        let commands = Rc::new(self.commands(cx));
        let folder = self.tab().state.place().folder().is_some();
        let style = self.icon_style(ICON, cx);
        let ranked = Rc::new(RefCell::new(Ranked::default()));
        let weak = cx.weak_entity();
        CommandPalette::new(t!("search.hint")).open(window, cx, move |handles, _, cx| {
            let query = handles.query(cx).trim().to_string();
            let mut ranked = ranked.borrow_mut();
            if ranked.query.as_ref() != Some(&query) {
                ranked.files = rank_paths(&query, names.iter().map(String::as_str), MAX_FILES);
                ranked.query = Some(query.clone());
            }
            let entries: Vec<(Arc<Entry>, Vec<usize>)> = ranked
                .files
                .iter()
                .map(|found| (rows[found.index].entry.clone(), found.positions.clone()))
                .collect();
            let best_file = ranked.files.first().map(|found| found.score);
            let content = Content {
                query,
                entries,
                best_file,
                recents: &recents,
                commands: &commands,
                folder,
                style: &style,
            };
            content.render(handles, weak.clone(), cx)
        });
    }

    fn run_chosen(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        match chosen {
            Chosen::Go(folder) => self.go(Place::Folder(folder), cx),
            Chosen::Open(entry) => self.open_entry(&entry, window, cx),
            Chosen::Find(text) => self.find_files(&text, window, cx),
            Chosen::Run(action) => {
                // Once the dialog is gone, from the files, as its key would.
                self.focus.focus(window, cx);
                window.defer(cx, move |window, cx| window.dispatch_action(action, cx));
            }
        }
    }
}

/// What the palette shows for a query.
struct Content<'a> {
    query: String,
    entries: Vec<(Arc<Entry>, Vec<usize>)>,
    best_file: Option<i32>,
    recents: &'a [(PathBuf, String)],
    commands: &'a [PaletteAction],
    folder: bool,
    style: &'a IconStyle,
}

impl Content<'_> {
    fn render(self, handles: &PaletteHandles, weak: WeakEntity<AppView>, cx: &App) -> AnyElement {
        let mut files = Vec::new();
        let mut file_group = CommandGroup::new().label(match self.query.is_empty() {
            true => t!("palette.recents").into_owned(),
            false => t!("palette.files").into_owned(),
        });
        for (entry, positions) in self.entries {
            let (row, style) = (entry.clone(), self.style.clone());
            file_group = file_group.item(CommandItem::new().child(move |_, cx| {
                let name = highlighted(&row.name, &positions, cx);
                palette_row(item_icon(&row, None, None, &style), name, None, cx)
            }));
            files.push(Chosen::Open(entry));
        }
        let names: Vec<String> = self.recents.iter().map(|(_, name)| name.clone()).collect();
        let recents = rank_labels(&self.query, &names);
        for found in recents.iter().take(8) {
            let (path, name) = self.recents[found.index].clone();
            let positions = found.positions.clone();
            let above = path.parent().map(name_of).unwrap_or_default();
            file_group = file_group.item(CommandItem::new().child(move |_, cx| {
                palette_row(
                    icon_leading(IconName::FolderClock, cx),
                    highlighted(&name, &positions, cx),
                    Some(above.clone().into()),
                    cx,
                )
            }));
            files.push(Chosen::Go(path));
        }
        if self.folder && !self.query.is_empty() {
            let label = t!("palette.find", text = self.query).into_owned();
            file_group = file_group.item(CommandItem::new().child(move |_, cx| {
                palette_row(
                    icon_leading(IconName::Search, cx),
                    div().truncate().child(label.clone()),
                    None,
                    cx,
                )
            }));
            files.push(Chosen::Find(self.query.clone()));
        }
        let labels: Vec<String> = self.commands.iter().map(|row| row.label.clone()).collect();
        let ranked = rank_labels(&self.query, &labels);
        let mut actions = Vec::new();
        let mut action_group = CommandGroup::new().label(t!("palette.actions").into_owned());
        for found in &ranked {
            let command = &self.commands[found.index];
            let (label, icon, keys) = (command.label.clone(), command.icon, command.keys.clone());
            let positions = found.positions.clone();
            action_group = action_group.item(CommandItem::new().child(move |_, cx| {
                palette_row(
                    icon_leading(icon, cx),
                    highlighted(&label, &positions, cx),
                    keys.clone(),
                    cx,
                )
            }));
            actions.push(Chosen::Run(command.action.boxed_clone()));
        }
        // The group with the best match goes first.
        let best_recent = recents.first().map(|found| found.score);
        let best_action = ranked.first().map(|found| found.score);
        let actions_first = !self.query.is_empty() && best_action > self.best_file.max(best_recent);
        let groups = match actions_first {
            true => [(action_group, actions), (file_group, files)],
            false => [(file_group, files), (action_group, actions)],
        };
        // A group without rows would leave its title alone.
        let mut command: Command = palette_list(handles, cx);
        let mut chosen = Vec::new();
        for (group, rows) in groups {
            if !rows.is_empty() {
                command = command.group(group);
                chosen.push(rows);
            }
        }
        let chosen = RefCell::new(chosen);
        command
            .on_confirm(move |index, window, cx| {
                let mut chosen = chosen.borrow_mut();
                let Some(rows) = chosen.get_mut(index.section) else {
                    return;
                };
                if index.row >= rows.len() {
                    return;
                }
                let run = rows.swap_remove(index.row);
                window.close_dialog(cx);
                let _ = weak.update(cx, |view, cx| view.run_chosen(run, window, cx));
            })
            .into_any_element()
    }
}
