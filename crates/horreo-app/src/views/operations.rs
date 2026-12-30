//! What is done to the files: new folder, rename, cut, copy, paste, duplicate, trash, delete,
//! compress and undo.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::*;
use gpui_kit::*;
use horreo_core::crumbs::name_of;
use horreo_core::name::NameError;
use horreo_desktop::{clipboard, fardo};
use horreo_fs::edit::{self, EditError};
use horreo_fs::{Action, Report, Request, transfer, trash_bin};
use rust_i18n::t;
use telaio_ui::components::{ConfirmDialog, open_confirm_dialog};

use crate::state::locale::plural;
use crate::state::place::Place;
use crate::state::transfers::Work;

use super::root::AppView;

/// Steps that can be undone.
const UNDO_LIMIT: usize = 50;

/// Something done that Undo takes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoStep {
    /// New items, which go to the trash.
    Created(Vec<PathBuf>),
    Renamed {
        from: PathBuf,
        to: PathBuf,
    },
    /// Where each item was and where it is.
    Moved(Vec<(PathBuf, PathBuf)>),
    Trashed(Vec<PathBuf>),
}

/// What was cut or copied here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// The name being typed on an item.
pub struct Rename {
    pub path: PathBuf,
    pub input: Entity<InputState>,
    _subscription: Subscription,
}

impl AppView {
    pub(super) fn record(&mut self, step: UndoStep) {
        self.undo.push(step);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
    }

    /// The selected items, unless the place is one whose items are not files to work with.
    fn selected_files(&self) -> Vec<PathBuf> {
        match self.tab().state.place() {
            Place::Folder(_) => self.tab().state.selected_paths(),
            Place::Server(_) | Place::Trash => Vec::new(),
        }
    }

    pub(super) fn notify_error(text: String, window: &mut Window, cx: &mut App) {
        window.push_notification(Notification::error(text), cx);
    }

    /// Lists again the folders on screen that hold `paths`. The watcher does it for the disks, but
    /// a network folder does not report its changes.
    pub(super) fn refresh_around(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.changed(paths, cx);
        if self.tab().find.is_some() {
            self.recheck_found(cx);
        }
        if *self.tab().state.place() == Place::Trash {
            self.list_place(cx);
        }
    }

    // New folder.

    /// Creates a folder in the one shown and starts typing its name.
    pub(super) fn new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.tab().state.place().folder().map(Path::to_path_buf) else {
            return;
        };
        let name = t!("action.new_folder").into_owned();
        let create = cx.background_spawn(async move { edit::create_folder(&folder, &name) });
        cx.spawn_in(window, async move |this, cx| {
            let result = create.await;
            let _ = this.update_in(cx, |view, window, cx| match result {
                Ok(path) => {
                    view.record(UndoStep::Created(vec![path.clone()]));
                    view.rename_when_listed = Some(path.clone());
                    view.tab_mut().state.select_when_listed(vec![path]);
                    view.list_place(cx);
                }
                Err(error) => Self::notify_error(edit_error(&error), window, cx),
            });
        })
        .detach();
    }

    // Rename.

    /// Starts typing the name of the selected item.
    pub(super) fn rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let [path] = self.selected_files().as_slice() {
            self.start_rename(path.clone(), window, cx);
        }
    }

    pub(super) fn start_rename(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = &self.tab().state;
        let Some(index) = tab.index_of(&path) else {
            return;
        };
        let entry = &tab.rows()[index].entry;
        let name = entry.name.clone();
        // The extension stays out of the selection, so typing keeps it.
        let stem = match entry.is_folder() {
            true => name.len(),
            false => horreo_core::name::split(&name).0.len(),
        };
        let input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value(name, window, cx);
            input.set_selected_range(0..stem, cx);
            input
        });
        let subscription =
            cx.subscribe_in(&input, window, |view, _, event, window, cx| match event {
                InputEvent::PressEnter { .. } => view.commit_rename(window, cx),
                // As every file manager: a click elsewhere keeps the new name. Going to another
                // window is not one, and the field is still there on the way back.
                InputEvent::Blur if window.is_window_active() => view.commit_rename(window, cx),
                _ => {}
            });
        // After the menu that started it has closed and given the focus back.
        let focus = input.clone();
        window.defer(cx, move |window, cx| {
            focus.update(cx, |input, cx| input.focus(window, cx));
        });
        self.rename = Some(Rename {
            path,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(super) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    /// Gives the focus back to the files when a name is done, unless something else took it: a
    /// click on another field, or the key that opens one.
    pub(super) fn leave_field(
        &self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = input.focus_handle(cx);
        if window.focused(cx).is_none_or(|focused| focused == field) {
            self.focus.focus(window, cx);
        }
    }

    fn commit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        let name = rename.input.read(cx).value().trim().to_string();
        let from = rename.path;
        self.leave_field(&rename.input, window, cx);
        cx.notify();
        if name.is_empty() || name == name_of(&from) {
            return;
        }
        let path = from.clone();
        let work = cx.background_spawn(async move { edit::rename(&path, &name) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |view, window, cx| match result {
                Ok(to) => {
                    view.record(UndoStep::Renamed {
                        from: from.clone(),
                        to: to.clone(),
                    });
                    view.tab_mut().state.select_when_listed(vec![to]);
                    view.refresh_around(&[from], cx);
                }
                Err(error) => Self::notify_error(edit_error(&error), window, cx),
            });
        })
        .detach();
    }

    // Clipboard.

    pub(super) fn copy_items(&mut self, cut: bool, cx: &mut Context<Self>) {
        let paths = self.selected_files();
        if paths.is_empty() {
            return;
        }
        self.clip = Some(Clip {
            paths: paths.clone(),
            cut,
        });
        cx.background_spawn(async move { clipboard::write(&paths) })
            .detach();
        cx.notify();
    }

    pub(super) fn is_cut(&self, path: &Path) -> bool {
        self.clip
            .as_ref()
            .is_some_and(|clip| clip.cut && clip.paths.iter().any(|cut| cut == path))
    }

    /// Pastes the files of the clipboard into the folder shown, whoever copied them.
    pub(super) fn paste_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.tab().state.place().folder().map(Path::to_path_buf) else {
            return;
        };
        let clip = self.clip.clone();
        let read = cx.background_spawn(async move { resolve_clip(clip, clipboard::read()) });
        cx.spawn_in(window, async move |this, cx| {
            let clip = read.await;
            let _ = this.update_in(cx, |view, window, cx| {
                if clip.paths.is_empty() {
                    return;
                }
                let action = if clip.cut { Action::Move } else { Action::Copy };
                if clip.cut {
                    // What was cut can only be pasted once.
                    view.clip = None;
                }
                view.start_transfer(action, clip.paths, folder, window, cx);
            });
        })
        .detach();
    }

    pub(super) fn duplicate_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_files();
        if let Some(folder) = self.tab().state.place().folder().map(Path::to_path_buf) {
            self.start_transfer(Action::Copy, paths, folder, window, cx);
        }
    }

    pub(super) fn compress_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.tab().state.selected_entries();
        let Some(folder) = self.tab().state.place().folder().map(Path::to_path_buf) else {
            return;
        };
        let name = match entries.as_slice() {
            [] => return,
            [entry] if entry.is_folder() => entry.name.clone(),
            [entry] => horreo_core::name::split(&entry.name).0.to_string(),
            _ => Place::Folder(folder.clone()).name(),
        };
        let paths = entries.iter().map(|entry| entry.path.clone()).collect();
        if self.fardo.is_some() {
            self.run_fardo(fardo::Task::Compress, paths, window, cx);
            return;
        }
        self.start_job(Work::Compress(paths, folder, name), window, cx);
    }

    /// Looks for Fardo again: it can be installed or removed while Hórreo is open.
    pub(super) fn look_for_fardo(&mut self, cx: &mut Context<Self>) {
        let find = cx.background_spawn(async { fardo::find() });
        cx.spawn(async move |this, cx| {
            let found = find.await;
            // Only the menu shows it, and it reads it when it opens.
            let _ = this.update(cx, |view, _| view.fardo = found);
        })
        .detach();
    }

    /// Extracts or compresses the selected items with Fardo, which does the rest in its window.
    pub(super) fn run_fardo(
        &mut self,
        task: fardo::Task,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(program) = self.fardo.clone() else {
            return;
        };
        self.run_outside(
            move || fardo::run(&program, &task, &paths),
            |error| t!("open.failed", name = "Fardo", error = error).into_owned(),
            window,
            cx,
        );
    }

    /// Asks for a folder and extracts the archives in it.
    pub(super) fn extract_to(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("action.extract").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let folder = match asked.await {
                Ok(Ok(Some(folders))) => folders.into_iter().next(),
                Ok(Err(error)) => {
                    log::warn!("the system could not ask for a folder: {error}");
                    None
                }
                _ => None,
            };
            let Some(folder) = folder else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| {
                view.run_fardo(fardo::Task::ExtractTo(folder), paths, window, cx)
            });
        })
        .detach();
    }

    /// Copies or moves items into a folder.
    pub(super) fn start_transfer(
        &mut self,
        action: Action,
        sources: Vec<PathBuf>,
        destination: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        let request = Request {
            action,
            sources,
            destination,
        };
        self.start_job(Work::Transfer(request), window, cx);
    }

    /// What was dropped on a folder: copied with Ctrl, moved with Shift, and without them moved
    /// inside a disk and copied to another.
    pub(super) fn drop_into(
        &mut self,
        sources: Vec<PathBuf>,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Onto itself, or where it already is.
        if sources.is_empty()
            || sources.contains(&folder)
            || sources.iter().all(|path| path.parent() == Some(&folder))
        {
            return;
        }
        let modifiers = window.modifiers();
        if modifiers.secondary(cx) || modifiers.shift {
            let action = match modifiers.shift {
                true => Action::Move,
                false => Action::Copy,
            };
            self.start_transfer(action, sources, folder, window, cx);
            return;
        }
        let (first, target) = (sources[0].clone(), folder.clone());
        let action = cx.background_spawn(async move { transfer::drop_action(&first, &target) });
        cx.spawn_in(window, async move |this, cx| {
            let action = action.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.start_transfer(action, sources, folder, window, cx);
            });
        })
        .detach();
    }

    /// After a job ended: what can be undone, what failed, and the new items selected.
    pub(super) fn job_ended(
        &mut self,
        work: &Work,
        report: &Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placed = report.placed.clone();
        let new: Vec<PathBuf> = placed.iter().map(|(_, to)| to.clone()).collect();
        let moved = matches!(work, Work::Transfer(request) if request.action == Action::Move);
        if !placed.is_empty() {
            self.record(match moved {
                true => UndoStep::Moved(placed.clone()),
                false => UndoStep::Created(new.clone()),
            });
        }
        if self.tab().state.place().folder() == Some(work.destination()) && !new.is_empty() {
            self.tab_mut().state.select_when_listed(new);
        }
        let mut touched = vec![work.destination().join("x")];
        if let Work::Transfer(request) = work
            && moved
        {
            touched.extend(request.sources.iter().cloned());
        }
        self.refresh_around(&touched, cx);
        if let Some(first) = report.failures.first() {
            let mut text = format!("{}: {}", name_of(&first.path), first.message);
            if report.failures.len() > 1 {
                text = format!(
                    "{}\n{text}",
                    plural("transfer.failed", report.failures.len())
                );
            }
            Self::notify_error(text, window, cx);
        }
    }

    // Trash and delete.

    pub(super) fn trash_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if *self.tab().state.place() == Place::Trash {
            self.confirm_purge(false, window, cx);
            return;
        }
        let paths = self.selected_files();
        if paths.is_empty() {
            return;
        }
        if !self.settings.confirm_trash {
            self.trash(paths, true, window, cx);
            return;
        }
        let weak = cx.weak_entity();
        let label = t!("action.trash").into_owned();
        confirm(
            t!("trash.confirm").into_owned(),
            names(&paths),
            label,
            false,
            move |window, cx| {
                let _ = weak.update(cx, |view, cx| view.trash(paths.clone(), true, window, cx));
            },
            window,
            cx,
        );
    }

    /// Moves items to the trash. The ones that cannot go there (most network folders have none)
    /// are offered for deleting.
    fn trash(
        &mut self,
        paths: Vec<PathBuf>,
        undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_after(&paths);
        let sent = paths.clone();
        let work = cx.background_spawn(async move { trash_bin::send(&sent) });
        cx.spawn_in(window, async move |this, cx| {
            let failed = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                let left: Vec<PathBuf> = failed.iter().map(|(path, _)| path.clone()).collect();
                let gone: Vec<PathBuf> = paths
                    .iter()
                    .filter(|path| !left.contains(path))
                    .cloned()
                    .collect();
                if undo && !gone.is_empty() {
                    view.record(UndoStep::Trashed(gone));
                }
                view.refresh_around(&paths, cx);
                if let Some((_, error)) = failed.first() {
                    log::warn!("items could not go to the trash: {error}");
                    view.confirm_delete(left, t!("trash.unavailable").into_owned(), window, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if *self.tab().state.place() == Place::Trash {
            self.confirm_purge(false, window, cx);
            return;
        }
        let paths = self.selected_files();
        if !paths.is_empty() {
            self.confirm_delete(paths, t!("delete.confirm").into_owned(), window, cx);
        }
    }

    fn confirm_delete(
        &mut self,
        paths: Vec<PathBuf>,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let text = format!("{}\n\n{}", names(&paths), t!("delete.warning"));
        confirm(
            title,
            text,
            t!("action.delete").into_owned(),
            true,
            move |window, cx| {
                let _ = weak.update(cx, |view, cx| view.delete(paths.clone(), window, cx));
            },
            window,
            cx,
        );
    }

    fn delete(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.select_after(&paths);
        let gone = paths.clone();
        let work = cx.background_spawn(async move { edit::delete(&gone) });
        cx.spawn_in(window, async move |this, cx| {
            let failed = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.refresh_around(&paths, cx);
                if let Some((path, error)) = failed.first() {
                    Self::notify_error(format!("{}: {error}", name_of(path)), window, cx);
                }
            });
        })
        .detach();
    }

    /// Selects the item after the ones that go away, so the keyboard goes on from there.
    fn select_after(&mut self, paths: &[PathBuf]) {
        let tab = &mut self.tab_mut().state;
        let rows = tab.rows();
        let goes = |path: &Path| paths.iter().any(|gone| gone == path);
        let Some(last) = rows.iter().rposition(|row| goes(&row.entry.path)) else {
            return;
        };
        let next = rows[last + 1..]
            .iter()
            .chain(rows[..last].iter().rev())
            .find(|row| !goes(&row.entry.path));
        if let Some(next) = next {
            tab.click(&next.entry.path, false, false);
        }
    }

    // The trash itself.

    /// The selected items of the trash.
    fn selected_trashed(&self) -> Vec<trash_bin::Trashed> {
        let paths = self.tab().state.selected_paths();
        self.trashed
            .iter()
            .filter(|(path, _)| paths.contains(path))
            .map(|(_, item)| item.clone())
            .collect()
    }

    pub(super) fn restore_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.selected_trashed();
        self.restore(items, window, cx);
    }

    fn restore(
        &mut self,
        items: Vec<trash_bin::Trashed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = items.iter().map(|item| item.original.clone()).collect();
        let work = cx.background_spawn(async move { trash_bin::restore(items) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.tab_mut().state.select_when_listed(paths.clone());
                view.refresh_around(&paths, cx);
                if let Err(error) = result {
                    let text = t!("trash.restore_failed", error = error.to_string());
                    Self::notify_error(text.into_owned(), window, cx);
                }
            });
        })
        .detach();
    }

    /// Empties the trash from anywhere: what it has is read first.
    pub(super) fn empty_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async { trash_bin::list() });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(items) = read.await else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| {
                view.trashed = items
                    .into_iter()
                    .map(|item| (item.stored(), item))
                    .collect();
                view.confirm_purge(true, window, cx);
            });
        })
        .detach();
    }

    /// Asks before deleting the selected items of the trash, or all of them.
    pub(super) fn confirm_purge(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<trash_bin::Trashed> = match all {
            true => self.trashed.iter().map(|(_, item)| item.clone()).collect(),
            false => self.selected_trashed(),
        };
        if items.is_empty() {
            return;
        }
        let title = match all {
            true => t!("trash.empty_confirm"),
            false => t!("delete.confirm"),
        };
        let what = match items.as_slice() {
            [item] => item.name.clone(),
            items => plural("status.items", items.len()),
        };
        let label = match all {
            true => t!("action.empty_trash"),
            false => t!("action.delete"),
        };
        let weak = cx.weak_entity();
        confirm(
            title.into_owned(),
            format!("{what}\n\n{}", t!("delete.warning")),
            label.into_owned(),
            true,
            move |window, cx| {
                let _ = weak.update(cx, |view, cx| view.purge(items.clone(), window, cx));
            },
            window,
            cx,
        );
    }

    fn purge(
        &mut self,
        items: Vec<trash_bin::Trashed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let work = cx.background_spawn(async move { trash_bin::purge(items) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.refresh_around(&[], cx);
                if let Err(error) = result {
                    Self::notify_error(error.to_string(), window, cx);
                }
            });
        })
        .detach();
    }

    // Undo.

    /// Takes back the last thing done.
    pub(super) fn undo_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.undo.pop() else {
            return;
        };
        self.undo_step(step, window, cx);
    }

    /// Takes back one job of the list, wherever it is in the history.
    pub(super) fn undo_placed(
        &mut self,
        placed: &[(PathBuf, PathBuf)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new: Vec<PathBuf> = placed.iter().map(|(_, to)| to.clone()).collect();
        let position = self.undo.iter().rposition(|step| match step {
            UndoStep::Moved(moved) => moved == placed,
            UndoStep::Created(created) => *created == new,
            UndoStep::Renamed { .. } | UndoStep::Trashed(_) => false,
        });
        if let Some(position) = position {
            let step = self.undo.remove(position);
            self.undo_step(step, window, cx);
        }
    }

    /// Whether the job of `placed` can still be undone.
    pub(super) fn can_undo_placed(&self, placed: &[(PathBuf, PathBuf)]) -> bool {
        !placed.is_empty()
            && self.undo.iter().any(|step| match step {
                UndoStep::Moved(moved) => moved == placed,
                UndoStep::Created(created) => {
                    created.len() == placed.len()
                        && created.iter().zip(placed).all(|(new, (_, to))| new == to)
                }
                UndoStep::Renamed { .. } | UndoStep::Trashed(_) => false,
            })
    }

    fn undo_step(&mut self, step: UndoStep, window: &mut Window, cx: &mut Context<Self>) {
        let moved = match step {
            UndoStep::Created(paths) => {
                self.trash(paths, false, window, cx);
                return;
            }
            UndoStep::Trashed(paths) => {
                let find = cx.background_spawn(async move {
                    let items = trash_bin::list().unwrap_or_default();
                    paths
                        .iter()
                        .filter_map(|path| trash_bin::newest_of(&items, path))
                        .collect::<Vec<_>>()
                });
                cx.spawn_in(window, async move |this, cx| {
                    let items = find.await;
                    let _ = this.update_in(cx, |view, window, cx| view.restore(items, window, cx));
                })
                .detach();
                return;
            }
            UndoStep::Renamed { from, to } => vec![(from, to)],
            UndoStep::Moved(placed) => placed,
        };
        let placed = Arc::new(moved);
        let back = placed.clone();
        let work = cx.background_spawn(async move { edit::move_back(&back) });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |view, window, cx| {
                let old: Vec<PathBuf> = placed.iter().map(|(from, _)| from.clone()).collect();
                let touched: Vec<PathBuf> = placed
                    .iter()
                    .flat_map(|(from, to)| [from.clone(), to.clone()])
                    .collect();
                view.tab_mut().state.select_when_listed(old);
                view.refresh_around(&touched, cx);
                if let Err(error) = result {
                    let text = t!("undo.failed", error = edit_error(&error));
                    Self::notify_error(text.into_owned(), window, cx);
                }
            });
        })
        .detach();
    }
}

/// What to paste: the files of the clipboard, cut when they are the ones cut here. The system may
/// follow the links of the paths it gets, so the ones of this window win.
fn resolve_clip(own: Option<Clip>, found: Vec<PathBuf>) -> Clip {
    let real = |path: &PathBuf| std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
    match own {
        Some(own)
            if own.paths == found
                || own.paths.iter().map(real).eq(found.iter().map(real))
                // The system took no files (an X11 without a clipboard): there is only this.
                || found.is_empty() =>
        {
            own
        }
        _ => Clip {
            paths: found,
            cut: false,
        },
    }
}

/// The name of the only item, or how many there are.
fn names(paths: &[PathBuf]) -> String {
    match paths {
        [path] => name_of(path),
        paths => plural("status.items", paths.len()),
    }
}

/// Why a name was not accepted, in the language of the app.
fn edit_error(error: &EditError) -> String {
    match error {
        EditError::Name(NameError::Empty) => t!("name.empty").into_owned(),
        EditError::Name(NameError::Character) => t!("name.character").into_owned(),
        EditError::Name(NameError::Reserved) => t!("name.reserved").into_owned(),
        EditError::Taken => t!("name.taken").into_owned(),
        error => error.to_string(),
    }
}

pub(super) fn confirm(
    title: String,
    text: String,
    label: String,
    destructive: bool,
    run: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    open_confirm_dialog(
        window,
        cx,
        ConfirmDialog {
            title: title.into(),
            text: text.into(),
            confirm_label: label.into(),
            destructive,
            show_cancel: true,
            icon: None,
            on_confirm: Rc::new(run),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::{Clip, resolve_clip};

    fn clip(paths: &[&str], cut: bool) -> Clip {
        Clip {
            paths: paths.iter().map(Into::into).collect(),
            cut,
        }
    }

    #[test]
    fn files_cut_here_move_and_others_copy() {
        let own = clip(&["/x/a", "/x/b"], true);
        assert_eq!(resolve_clip(Some(own.clone()), own.paths.clone()), own);
        let other = clip(&["/x/c"], false);
        assert_eq!(resolve_clip(Some(own.clone()), other.paths.clone()), other);
        assert_eq!(resolve_clip(Some(own.clone()), Vec::new()), own);
        assert_eq!(resolve_clip(None, Vec::new()), clip(&[], false));
    }
}
