//! Going to places: listing them in the background, watching them, and the tabs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::notification::Notification;
use gpui_kit::component::*;
use gpui_kit::*;
use horreo_core::{Entry, EntryKind, Scheme, ServerAddress, Sorting, sort_entries};
use horreo_fs::list::Progress;
use horreo_fs::trash_bin::Trashed;
use horreo_fs::watch::FolderWatcher;
use horreo_fs::{list, places, trash_bin, watch};
use horreo_net::{ConnectError, Credentials, wsl};
use rust_i18n::t;

use crate::state::format;
use crate::state::launch::Target;
use crate::state::place::Place;
use crate::state::recents;
use crate::state::settings::ViewMode;
use crate::state::tab::{Listing, Opening, Tab};

use super::network::{asks_the_user, connect_error, share_entries};
use super::root::{AppView, OpenTab};

/// How long changes are gathered before listing again: a copy of a thousand files is one refresh
/// every so often, not a thousand.
const GATHER: Duration = Duration::from_millis(150);
/// How often a place that is opening tells how far it is.
const OPENING_TICK: Duration = Duration::from_millis(250);

impl AppView {
    /// The watcher of the folders on screen. Its task sleeps until something changes.
    pub(super) fn new_watcher(cx: &mut Context<Self>) -> FolderWatcher {
        let (send, receive) = async_channel::unbounded::<PathBuf>();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = receive.recv().await {
                cx.background_executor().timer(GATHER).await;
                let mut changed = vec![first];
                while let Ok(path) = receive.try_recv() {
                    changed.push(path);
                }
                let updated = this.update(cx, |view, cx| view.changed(&changed, cx));
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        FolderWatcher::new(move |path| {
            let _ = send.try_send(path);
        })
    }

    /// Lists again the folders on screen that `paths` belong to.
    pub(super) fn changed(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if *self.tab().state.place() == Place::Trash
            && let Some(folder) = trash_bin::folder()
            && paths.iter().any(|path| watch::affects(path, &folder))
        {
            self.list_place(cx);
        }
        for folder in self.shown_folders() {
            if paths.iter().any(|path| watch::affects(path, &folder)) {
                self.list_folder(folder, cx);
            }
        }
    }

    pub(super) fn shown_folders(&self) -> Vec<PathBuf> {
        let tab = &self.tab().state;
        match tab.view {
            ViewMode::Columns => tab.shown_folders(&self.column_folders()),
            _ => tab.shown_folders(&[]),
        }
    }

    pub(super) fn sync_watcher(&mut self) {
        let folders = self.shown_folders();
        self.tab_mut().state.keep_folders(&folders);
        let trash = match self.tab().state.place() {
            Place::Trash => trash_bin::folder().filter(|folder| folder.is_dir()),
            Place::Folder(_) | Place::Server(_) => None,
        };
        self.watcher.watch(folders.into_iter().chain(trash));
    }

    /// Lists the place and the other folders of the tab again, showing what there was meanwhile.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.list_place(cx);
        self.list_others(cx);
    }

    /// Lists again the folders on screen that do not say when they change, as the ones of the
    /// network.
    pub(super) fn refresh_untold(&mut self, cx: &mut Context<Self>) {
        let told =
            |folder: &Path| self.watcher.watches(folder) && places::is_local(folder, &self.volumes);
        let place = self.tab().state.place().folder().map(Path::to_path_buf);
        let place_is_told = place.as_deref().is_some_and(told);
        let others: Vec<PathBuf> = self
            .shown_folders()
            .into_iter()
            .filter(|folder| Some(folder) != place.as_ref() && !told(folder))
            .collect();
        // The window is also activated when it opens, with the first listing running.
        if !place_is_told && !self.tab().state.is_reading() {
            self.list_place(cx);
        }
        for folder in others {
            self.list_folder(folder, cx);
        }
    }

    /// Lists the folders on screen besides the place: the expanded ones and the columns.
    pub(super) fn list_others(&mut self, cx: &mut Context<Self>) {
        let place = self.tab().state.place().folder().map(Path::to_path_buf);
        for folder in self.shown_folders() {
            if Some(&folder) != place.as_ref() {
                self.list_folder(folder, cx);
            }
        }
    }

    pub(super) fn refresh_volumes(&mut self, cx: &mut Context<Self>) {
        self.refresh_connected(cx);
        self.refresh_distributions(cx);
        let list = cx.background_spawn(async { places::volumes() });
        cx.spawn(async move |this, cx| {
            let volumes = list.await;
            let _ = this.update(cx, |view, cx| {
                if view.volumes != volumes {
                    view.volumes = volumes;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Reading a folder of a stopped distribution starts it.
    #[cfg(windows)]
    fn note_started(&mut self, tab: u64, cx: &mut Context<Self>) {
        let place = self.tabs.iter().find(|other| other.state.id == tab);
        let Some(folder) = place.and_then(|tab| tab.state.place().folder()) else {
            return;
        };
        let was_stopped = self.distributions.iter().any(|distribution| {
            !distribution.running && folder.starts_with(wsl::path(&distribution.name))
        });
        if was_stopped {
            self.refresh_distributions(cx);
        }
    }

    /// The Linux distributions of WSL, which start and stop without a word. Empty on Linux.
    fn refresh_distributions(&mut self, cx: &mut Context<Self>) {
        if !cfg!(windows) {
            return;
        }
        let installed = cx.background_spawn(async { wsl::installed() });
        cx.spawn(async move |this, cx| {
            let mut found = installed.await;
            // The names do not wait for WSL to say which ones run.
            let _ = this.update(cx, |view, cx| {
                let names = |list: &[wsl::Distribution]| -> Vec<String> {
                    list.iter().map(|item| item.name.clone()).collect()
                };
                if names(&view.distributions) != names(&found) {
                    view.distributions = found.clone();
                    cx.notify();
                }
            });
            let running = cx.background_spawn(async move {
                wsl::find_running(&mut found);
                found
            });
            let distributions = running.await;
            let _ = this.update(cx, |view, cx| {
                if view.distributions != distributions {
                    view.distributions = distributions;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Lists a folder of the tab: its place, an expanded one or a column.
    pub(super) fn list_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if self.tab().state.place().folder() == Some(&folder) {
            self.list_place(cx);
            return;
        }
        let id = self.tab().state.id;
        let path = folder.clone();
        let sorting = self.tab().state.sorting();
        let read = on_a_thread(move || {
            list::read_folder(&path).map(|mut entries| {
                sort_entries(&mut entries, sorting);
                entries
            })
        });
        cx.spawn(async move |this, cx| {
            let Some(result) = read.await else {
                return;
            };
            let _ = this.update(cx, |view, cx| {
                let Some(tab) = view.tabs.iter_mut().find(|tab| tab.state.id == id) else {
                    return;
                };
                match result {
                    Ok(entries) => tab.state.set_folder(folder, entries, Some(sorting)),
                    Err(error) => {
                        log::debug!("a folder inside could not be listed: {error}");
                        tab.state.set_folder(folder, Vec::new(), None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lists the place of the active tab.
    pub(super) fn list_place(&mut self, cx: &mut Context<Self>) {
        let tab = &mut self.tab_mut().state;
        // The matches of a search are not a listing.
        if tab.is_searching() || !tab.start_reading() {
            return;
        }
        let tab = &self.tab().state;
        let (id, generation, place) = (tab.id, tab.generation, tab.place().clone());
        let credentials = match &place {
            Place::Server(address) => self.credentials(address),
            Place::Folder(_) | Place::Trash => None,
        };
        let start = Instant::now();
        let sorting = tab.sorting();
        let progress = Arc::new(Progress::default());
        if matches!(tab.listing, Listing::Loading(_)) {
            Self::tell_opening(id, generation, Arc::clone(&progress), cx);
        }
        // Sorting is part of the work: a large folder must not stop the window.
        let read = on_a_thread(move || {
            read_place(&place, credentials.as_ref(), &progress).map(|mut listed| {
                sort_entries(&mut listed.entries, sorting);
                listed
            })
        });
        cx.spawn(async move |this, cx| {
            let Some(result) = read.await else {
                return;
            };
            let read = start.elapsed();
            let _ = this.update(cx, |view, cx| {
                let Some(tab) = view.tabs.iter_mut().find(|tab| tab.state.id == id) else {
                    return;
                };
                // The tab went somewhere else meanwhile.
                if tab.state.generation != generation {
                    return;
                }
                #[cfg(windows)]
                if result.is_ok() {
                    view.note_started(id, cx);
                }
                let Some(tab) = view.tabs.iter_mut().find(|tab| tab.state.id == id) else {
                    return;
                };
                if tab.state.end_reading() && view.tab().state.id == id {
                    view.list_place(cx);
                }
                let Some(tab) = view.tabs.iter_mut().find(|tab| tab.state.id == id) else {
                    return;
                };
                let selecting = tab.state.is_selecting();
                let was_ready = tab.state.listing == Listing::Ready;
                let mut ask = None;
                match result {
                    Ok(Listed {
                        moved: Some(folder),
                        ..
                    }) => {
                        tab.state.replace(Place::Folder(folder));
                        view.refresh_connected(cx);
                        // Another tab is listed when it is shown.
                        if view.tab().state.id == id {
                            view.shown(cx);
                        }
                        return;
                    }
                    Ok(listed) => {
                        let shown = Instant::now();
                        tab.state.set_entries(listed.entries, Some(sorting));
                        log::debug!(
                            "listed {} items: {} ms in the background, {} ms in the window",
                            tab.state.rows().len(),
                            read.as_millis(),
                            shown.elapsed().as_millis()
                        );
                        if *tab.state.place() == Place::Trash {
                            view.trashed = listed.trashed;
                        }
                    }
                    Err(Unlisted { closest, .. }) if was_ready && closest.is_some() => {
                        // It was deleted or renamed by someone: go to where it was.
                        if let Some(folder) = closest {
                            view.go(Place::Folder(folder), cx);
                        }
                        return;
                    }
                    Err(Unlisted { message, asks, .. }) => {
                        log::warn!("a place could not be listed: {message}");
                        tab.state.set_failed(message);
                        if let (Some(error), Place::Server(address)) = (asks, tab.state.place()) {
                            ask = Some((address.clone(), error));
                        }
                    }
                }
                if std::mem::take(&mut view.select_first) {
                    tab.state.move_cursor(0, false);
                }
                if selecting && !tab.state.is_selecting() {
                    view.scroll_to_cursor();
                }
                if let Some((address, error)) = ask {
                    view.in_window(cx, |view, window, cx| {
                        // Not over the dialog that already asks.
                        if !window.has_active_dialog(cx) {
                            view.open_connect(Some(address), Some(error), window, cx)
                        }
                    });
                }
                if let Some(path) = view.rename_when_listed.clone()
                    && view.tab().state.index_of(&path).is_some()
                {
                    view.rename_when_listed = None;
                    view.in_window(cx, |view, window, cx| view.start_rename(path, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows that a place is opening while it does. A fast one ends before the first time.
    fn tell_opening(id: u64, generation: u64, progress: Arc<Progress>, cx: &mut Context<Self>) {
        let start = Instant::now();
        cx.spawn(async move |this, cx| {
            let mut wait = Opening::SHOWN_AFTER;
            loop {
                cx.background_executor().timer(wait).await;
                wait = OPENING_TICK;
                let opens = this.update(cx, |view, cx| {
                    let shown = view.tab().state.id == id;
                    let tab = view.tabs.iter_mut().map(|tab| &mut tab.state);
                    let mut tabs = tab.filter(|tab| tab.id == id && tab.generation == generation);
                    let opens = tabs
                        .next()
                        .is_some_and(|tab| tab.keep_opening(start.elapsed(), progress.get()));
                    if opens && shown {
                        cx.notify();
                    }
                    opens
                });
                if !opens.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// After the active tab or its place changed.
    pub(super) fn shown(&mut self, cx: &mut Context<Self>) {
        self.sync_watcher();
        self.refresh(cx);
        if let Some(folder) = self.tab().state.place().folder().map(Path::to_path_buf)
            && self.recents.folders.first() != Some(&folder)
        {
            self.recents.add(&folder);
            let recents = self.recents.clone();
            cx.background_spawn(async move { recents::save(&recents) })
                .detach();
        }
        cx.notify();
    }

    /// Takes the active tab to `place`.
    pub(super) fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        let moved = self.tab_mut().state.go(place);
        self.left_search(cx);
        if moved {
            self.scroll_to_top();
            self.shown(cx);
        }
    }

    /// Going to a place ends the search of the tab.
    fn left_search(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if tab.find.is_some() && !tab.state.is_searching() {
            tab.find = None;
            self.list_place(cx);
            cx.notify();
        }
    }

    pub(super) fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let moved = self.tab_mut().state.step(forward);
        self.left_search(cx);
        if moved {
            self.scroll_to_top();
            self.shown(cx);
        }
    }

    /// The folder above, with the one left selected.
    pub(super) fn go_up(&mut self, cx: &mut Context<Self>) {
        let tab = &self.tab().state;
        let left = tab.place().folder().map(Path::to_path_buf);
        if let Some(parent) = tab.parent() {
            self.go(Place::Folder(parent), cx);
            self.tab_mut()
                .state
                .select_when_listed(left.into_iter().collect());
        }
    }

    fn scroll_to_top(&mut self) {
        self.tab().scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// Opens a new tab at `place` and shows it.
    pub(super) fn open_tab(&mut self, place: Place, cx: &mut Context<Self>) {
        let sorting: Sorting = self.settings.sort;
        let id = self.next_tab;
        self.next_tab += 1;
        let mut state = Tab::new(
            id,
            place,
            self.settings.view,
            sorting,
            self.settings.show_hidden,
        );
        if let Some(chooser) = &self.chooser {
            state.set_wanted(chooser.choosing.wanted());
        }
        let tab = OpenTab {
            state,
            scroll: UniformListScrollHandle::new(),
            find: None,
        };
        let index = match self.tabs.is_empty() {
            true => 0,
            false => self.active + 1,
        };
        self.tabs.insert(index, tab);
        self.active = index;
        self.shown(cx);
    }

    /// Selects the files that another application shows with "Show in folder", as Windows asks for
    /// them.
    #[cfg(windows)]
    pub fn select_asked(
        &mut self,
        asked: async_channel::Receiver<horreo_desktop::folders::Asked>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let mut paths = Vec::new();
            while let Ok(file) = asked.recv().await {
                if !file.add {
                    paths.clear();
                }
                paths.push(file.path);
                let _ = this.update(cx, |view, cx| {
                    let state = &mut view.tab_mut().state;
                    // The user may have gone elsewhere meanwhile.
                    if state.place().folder() == paths[0].parent() {
                        state.select_when_listed(paths.clone());
                        view.scroll_to_cursor();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn open_target(
        &mut self,
        target: Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            Target::Place(place) => self.open_tab(place, cx),
            Target::Show(path) => {
                let folder = path.parent().unwrap_or(&path).to_path_buf();
                self.open_tab(Place::Folder(folder), cx);
                self.tab_mut().state.select_when_listed(vec![path]);
            }
            Target::Share(address) => {
                self.open_tab(Self::home(), cx);
                self.open_share(address, window, cx);
            }
        }
    }

    /// The + of the tabs: another one in the same place, as every file manager does with Ctrl+T.
    pub(super) fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.tab().state.place().clone();
        self.open_tab(place, cx);
        self.focus.focus(window, cx);
    }

    pub(super) fn activate_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index < self.tabs.len() && index != self.active {
            self.active = index;
            self.shown(cx);
        }
        self.focus.focus(window, cx);
    }

    pub(super) fn cycle_tab(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.len() as isize;
        let next = (self.active as isize + by).rem_euclid(count);
        self.activate_tab(next as usize, window, cx);
    }

    /// Closes a tab, or the window with the last one.
    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() == 1 {
            if self.should_close(window, cx) {
                window.remove_window();
            }
            return;
        }
        self.tabs.remove(index);
        if index < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        self.focus.focus(window, cx);
        self.shown(cx);
    }

    pub(super) fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let show = !self.settings.show_hidden;
        self.settings.show_hidden = show;
        for tab in &mut self.tabs {
            tab.state.set_show_hidden(show);
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.settings.show_sidebar = !self.settings.show_sidebar;
        self.save_settings(cx);
        cx.notify();
    }

    pub(super) fn set_sorting(&mut self, sorting: Sorting, cx: &mut Context<Self>) {
        self.tab_mut().state.set_sorting(sorting);
        self.settings.sort = sorting;
        self.save_settings(cx);
        self.scroll_to_cursor();
        cx.notify();
    }

    /// Opens an item: a folder in this tab, a file with its application.
    pub(super) fn open_entry(
        &mut self,
        entry: &Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (self.tab().state.place(), entry.kind) {
            (Place::Trash, _) => {}
            (Place::Server(_), _) => {
                if let Some(address) = Self::listed_share(&entry.path) {
                    self.open_share(address, window, cx);
                }
            }
            (_, EntryKind::Folder) => self.go(Place::Folder(entry.path.clone()), cx),
            (_, EntryKind::File) => self.open_file(entry.path.clone(), window, cx),
        }
    }

    pub(super) fn open_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.chooser.is_some() {
            self.choose_path(path, window, cx);
            return;
        }
        let name = horreo_core::crumbs::name_of(&path);
        self.run_outside(
            move || horreo_desktop::open::default(&path),
            move |error| t!("open.failed", name = name, error = error).into_owned(),
            window,
            cx,
        );
    }

    /// Opens several files, together the ones that share an application.
    fn open_files(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let name = format::items(paths.len());
        self.run_outside(
            move || horreo_desktop::open::several(&paths),
            move |error| t!("open.failed", name = name, error = error).into_owned(),
            window,
            cx,
        );
    }

    /// Opens the selected items: every file, or the only folder. More folders go to new tabs.
    pub(super) fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.tab().state.selected_entries();
        if let [entry] = entries.as_slice() {
            self.open_entry(entry, window, cx);
            return;
        }
        if *self.tab().state.place() == Place::Trash {
            return;
        }
        if self.chooser.is_some() {
            self.accept_choice(window, cx);
            return;
        }
        let mut files = Vec::new();
        for entry in entries {
            match entry.kind {
                EntryKind::Folder => self.open_tab(Place::Folder(entry.path.clone()), cx),
                EntryKind::File => files.push(entry.path.clone()),
            }
        }
        match files.len() {
            0 => {}
            1 => self.open_file(files.remove(0), window, cx),
            _ => self.open_files(files, window, cx),
        }
    }

    /// Starts something outside the app in the background and tells when it fails.
    pub(super) fn run_outside(
        &self,
        run: impl FnOnce() -> std::io::Result<()> + Send + 'static,
        message: impl FnOnce(String) -> String + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx.background_spawn(async move { run() });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = task.await {
                log::warn!("something could not be opened: {error}");
                let _ = cx.update(|window, cx| {
                    let text = message(error.to_string());
                    window.push_notification(Notification::error(text), cx);
                });
            }
        })
        .detach();
    }

    /// The folder the path actions work on: the only selected one, or the one shown.
    fn target_folder(&self) -> Option<PathBuf> {
        let tab = &self.tab().state;
        match tab.selected_entries().as_slice() {
            [entry] if entry.is_folder() => Some(entry.path.clone()),
            _ => tab.place().folder().map(Path::to_path_buf),
        }
    }

    pub(super) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(folder) = self.target_folder() {
            let terminal = self.settings.terminal.clone();
            self.run_outside(
                move || horreo_desktop::terminals::open(&folder, &terminal),
                |error| t!("open.terminal_failed", error = error).into_owned(),
                window,
                cx,
            );
        }
    }

    /// Copies the paths of the selected items, one per line, or the one of the folder shown.
    pub(super) fn copy_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = &self.tab().state;
        let mut paths = tab.selected_paths();
        if paths.is_empty() {
            paths.extend(tab.place().folder().map(Path::to_path_buf));
        }
        if !paths.is_empty() {
            let text: Vec<String> = paths
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            telaio_ui::components::copy_path(text.join("\n"), window, cx);
        }
    }

    /// Another window is another process.
    pub(super) fn new_window(&self) {
        let program = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok());
        let Some(program) = program else {
            log::warn!("cannot open a new window: the path of the executable is unknown");
            return;
        };
        let mut command = std::process::Command::new(program);
        command.args(self.tab().state.place().folder());
        std::thread::spawn(move || match command.spawn() {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(error) => log::warn!("cannot open a new window: {error}"),
        });
    }

    /// Brings the item the keyboard is on into view.
    pub(super) fn scroll_to_cursor(&self) {
        let tab = self.tab();
        if let Some(index) = tab.state.cursor() {
            if tab.state.view == ViewMode::Gallery {
                self.scroll_strip_to(index);
                return;
            }
            let row = match tab.state.view {
                ViewMode::Icons => index / self.grid_columns.get().max(1),
                _ => index,
            };
            tab.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }
}

/// Runs `work` on a thread of its own, which ends with it. The system then gives the memory of one
/// reading to the next: on the threads of the executor, each one keeps what its last large folder
/// needed.
fn on_a_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> {
    let (send, receive) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = send.try_send(work());
    });
    async move { receive.recv().await.ok() }
}

/// The items of a place.
#[derive(Default)]
struct Listed {
    entries: Vec<Arc<Entry>>,
    trashed: Vec<(PathBuf, Trashed)>,
    /// The folder a computer over SSH opens, to list instead.
    moved: Option<PathBuf>,
}

/// Why a place could not be read.
struct Unlisted {
    message: String,
    /// The closest folder above that exists, for a place that no longer does.
    closest: Option<PathBuf>,
    /// What a server wants from the user.
    asks: Option<ConnectError>,
}

/// Reads a place. Blocking.
fn read_place(
    place: &Place,
    credentials: Option<&Credentials>,
    progress: &Progress,
) -> Result<Listed, Unlisted> {
    match place {
        Place::Folder(path) => list::read_folder_telling(path, progress)
            .map(|entries| Listed {
                entries,
                ..Listed::default()
            })
            .map_err(|error| Unlisted {
                message: error.to_string(),
                closest: match error.kind() {
                    std::io::ErrorKind::NotFound => path
                        .ancestors()
                        .find(|path| path.is_dir())
                        .map(Path::to_path_buf),
                    _ => None,
                },
                asks: None,
            }),
        Place::Trash => {
            let items = trash_bin::list().map_err(|error| Unlisted {
                message: error.to_string(),
                closest: None,
                asks: None,
            })?;
            Ok(Listed {
                entries: items.iter().map(|item| Arc::new(item.entry())).collect(),
                trashed: items
                    .into_iter()
                    .map(|item| (item.stored(), item))
                    .collect(),
                moved: None,
            })
        }
        Place::Server(address) if address.scheme == Scheme::Sftp => {
            match horreo_net::connect(address, credentials) {
                Ok(path) => Ok(Listed {
                    moved: Some(path),
                    ..Listed::default()
                }),
                Err(error) => Err(refused(error, address)),
            }
        }
        Place::Server(address) => match horreo_net::shares(address, credentials) {
            Ok(shares) => Ok(Listed {
                entries: share_entries(shares),
                ..Listed::default()
            }),
            Err(error) => Err(refused(error, address)),
        },
    }
}

fn refused(error: ConnectError, address: &ServerAddress) -> Unlisted {
    Unlisted {
        message: connect_error(&error, address),
        closest: None,
        asks: Some(error).filter(asks_the_user),
    }
}
