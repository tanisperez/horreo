//! The menu of the right click: on items, on the empty part of a folder and in the trash.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::*;
use gpui_kit::*;
use horreo_core::Entry;
use rust_i18n::t;

use crate::actions::*;
use crate::state::place::Place;

use super::root::AppView;

impl AppView {
    /// Builds the menu for what is selected, which the right click has just set.
    pub(super) fn item_menu(
        view: &Entity<Self>,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let state = view.read(cx);
        let menu = menu.action_context(state.focus.clone()).min_w(px(236.0));
        let entries = state.tab().state.selected_entries();
        match state.tab().state.place() {
            Place::Trash => trash_menu(menu, !entries.is_empty(), state.trashed.is_empty()),
            Place::Server(_) => server_menu(menu, !entries.is_empty()),
            Place::Folder(_) if entries.is_empty() => folder_menu(menu, state),
            Place::Folder(_) => files_menu(view, menu, &entries, window, cx),
        }
    }

    pub(super) fn toggle_favorite(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let favorites = &mut self.settings.favorites;
        match favorites.iter().position(|favorite| *favorite == path) {
            Some(index) => {
                favorites.remove(index);
            }
            None => favorites.push(path),
        }
        self.save_settings(cx);
        cx.notify();
    }
}

fn item(icon: IconName, label: impl Into<SharedString>, action: impl Action) -> PopupMenuItem {
    PopupMenuItem::new(label)
        .icon(Icon::new(icon))
        .action(Box::new(action))
}

fn trash_menu(menu: PopupMenu, selected: bool, empty: bool) -> PopupMenu {
    menu.item(item(IconName::Undo2, t!("action.restore"), RestoreItems).disabled(!selected))
        .item(
            item(IconName::Trash, t!("action.delete"), DeleteItems)
                .danger()
                .disabled(!selected),
        )
        .separator()
        .item(
            item(IconName::Trash, t!("action.empty_trash"), EmptyTrash)
                .danger()
                .disabled(empty),
        )
}

fn server_menu(menu: PopupMenu, selected: bool) -> PopupMenu {
    menu.item(item(IconName::ExternalLink, t!("action.open"), OpenItem).disabled(!selected))
        .item(item(IconName::RefreshCw, t!("action.refresh"), Refresh))
}

fn folder_menu(menu: PopupMenu, state: &AppView) -> PopupMenu {
    menu.item(item(
        IconName::FolderPlus,
        t!("action.new_folder"),
        NewFolder,
    ))
    .item(item(
        IconName::ClipboardPaste,
        t!("action.paste"),
        PasteItems,
    ))
    .item(item(IconName::Undo2, t!("action.undo"), Undo).disabled(state.undo.is_empty()))
    .separator()
    .item(item(
        IconName::ListChecks,
        t!("action.select_all"),
        SelectAll,
    ))
    .item(item(IconName::RefreshCw, t!("action.refresh"), Refresh))
    .item(
        item(IconName::Eye, t!("action.show_hidden"), ToggleHidden)
            .checked(state.settings.show_hidden),
    )
    .separator()
    .item(item(IconName::Copy, t!("action.copy_path"), CopyPath))
    .item(item(
        IconName::SquareTerminal,
        t!("action.terminal"),
        OpenTerminal,
    ))
    .separator()
    .item(item(
        IconName::Info,
        t!("action.properties"),
        ShowProperties,
    ))
}

fn files_menu(
    view: &Entity<AppView>,
    menu: PopupMenu,
    entries: &[Arc<Entry>],
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let single = match entries {
        [entry] => Some(entry),
        _ => None,
    };
    let folder = single.filter(|entry| entry.is_folder());
    let mut menu = menu.item(item(IconName::ExternalLink, t!("action.open"), OpenItem));
    if let Some(folder) = folder {
        let (tab, path) = (view.clone(), folder.path.clone());
        menu = menu.item(
            PopupMenuItem::new(t!("action.open_in_tab"))
                .icon(Icon::new(IconName::Plus))
                .on_click(move |_, _, cx| {
                    tab.update(cx, |view, cx| {
                        view.open_tab(Place::Folder(path.clone()), cx);
                    });
                }),
        );
    } else if let Some(file) = single {
        menu = open_with(view, menu, file.path.clone(), window, cx);
    }
    menu = menu
        .item(item(IconName::Eye, t!("action.quick_look"), QuickLook))
        .separator()
        .item(item(IconName::Scissors, t!("action.cut"), CutItems))
        .item(item(IconName::Copy, t!("action.copy"), CopyItems))
        .item(item(
            IconName::CopyPlus,
            t!("action.duplicate"),
            DuplicateItems,
        ))
        .separator()
        .item(item(IconName::Pencil, t!("action.rename"), RenameItem).disabled(single.is_none()))
        .item(item(
            IconName::Archive,
            t!("action.compress"),
            CompressItems,
        ));
    if let Some(folder) = folder {
        let (favorite, path) = (view.clone(), folder.path.clone());
        let label = match view.read(cx).settings.favorites.contains(&path) {
            true => t!("action.remove_favorite"),
            false => t!("action.add_favorite"),
        };
        menu = menu.item(
            PopupMenuItem::new(label)
                .icon(Icon::new(IconName::Star))
                .on_click(move |_, _, cx| {
                    favorite.update(cx, |view, cx| view.toggle_favorite(path.clone(), cx));
                }),
        );
    }
    menu.item(item(IconName::Clipboard, t!("action.copy_path"), CopyPath))
        .item(item(
            IconName::SquareTerminal,
            t!("action.terminal"),
            OpenTerminal,
        ))
        .separator()
        .item(item(IconName::Trash, t!("action.trash"), TrashItems).danger())
        .separator()
        .item(item(
            IconName::Info,
            t!("action.properties"),
            ShowProperties,
        ))
}

/// The applications for a file. Asking the system for them takes a moment, so the submenu fills
/// in when they come.
#[cfg(target_os = "linux")]
fn open_with(
    view: &Entity<AppView>,
    menu: PopupMenu,
    path: PathBuf,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    use horreo_desktop::open;
    let view = view.clone();
    menu.submenu_with_icon(
        Some(Icon::new(IconName::AppWindow)),
        t!("action.open_with"),
        window,
        cx,
        move |menu, window, cx| {
            let languages = vec![rust_i18n::locale().to_string()];
            let (file, view) = (path.clone(), view.clone());
            let find = {
                let path = path.clone();
                cx.background_spawn(async move { open::for_file(&path, &languages) })
            };
            cx.spawn_in(window, async move |menu, cx| {
                let applications = find.await;
                let _ = menu.update_in(cx, |menu, window, cx| {
                    menu.rebuild(window, cx, |menu, _, _| {
                        if applications.is_empty() {
                            return menu.item(
                                PopupMenuItem::new(t!("open.no_applications")).disabled(true),
                            );
                        }
                        applications.into_iter().enumerate().fold(
                            menu,
                            |menu, (index, application)| {
                                // The first one is the default.
                                let label = match index {
                                    0 => t!("open.default", name = application.name).into_owned(),
                                    _ => application.name.clone(),
                                };
                                let (file, view) = (file.clone(), view.clone());
                                menu.item(PopupMenuItem::new(label).on_click(
                                    move |_, window, cx| {
                                        let (application, file) =
                                            (application.clone(), file.clone());
                                        let name = application.name.clone();
                                        view.update(cx, |view, cx| {
                                            view.run_outside(
                                                move || open::with(&application, &file),
                                                move |error| {
                                                    t!("open.failed", name = name, error = error)
                                                        .into_owned()
                                                },
                                                window,
                                                cx,
                                            );
                                        });
                                    },
                                ))
                            },
                        )
                    });
                });
            })
            .detach();
            menu.item(PopupMenuItem::new(t!("open.looking")).disabled(true))
        },
    )
}

/// Windows has its own list of applications.
#[cfg(not(target_os = "linux"))]
fn open_with(
    view: &Entity<AppView>,
    menu: PopupMenu,
    path: PathBuf,
    _: &mut Window,
    _: &mut Context<PopupMenu>,
) -> PopupMenu {
    let view = view.clone();
    menu.item(
        PopupMenuItem::new(t!("action.open_with"))
            .icon(Icon::new(IconName::AppWindow))
            .on_click(move |_, window, cx| {
                let path = path.clone();
                view.update(cx, |view, cx| {
                    view.run_outside(
                        move || horreo_desktop::open::choose(&path),
                        |error| error,
                        window,
                        cx,
                    );
                });
            }),
    )
}
