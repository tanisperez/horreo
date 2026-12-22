//! The sheet with every key (`F1`), read from the bindings.

use gpui_kit::*;
use rust_i18n::t;
use telaio_ui::components::{Shortcut, ShortcutGroup, open_shortcuts_dialog};

use crate::actions::*;

use super::keys::hint;
use super::root::AppView;

impl AppView {
    pub(super) fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = |label: &str, action: &dyn Action| {
            let keys = hint(action, cx).unwrap_or_default();
            let keys: Vec<&str> = keys.split('+').collect();
            Shortcut::new(t!(label), &keys)
        };
        let groups = vec![
            ShortcutGroup {
                title: t!("shortcuts.files").into_owned(),
                shortcuts: vec![
                    row("action.open", &OpenItem),
                    row("action.quick_look", &QuickLook),
                    row("action.new_folder", &NewFolder),
                    row("action.rename", &RenameItem),
                    row("action.cut", &CutItems),
                    row("action.copy", &CopyItems),
                    row("action.paste", &PasteItems),
                    row("action.duplicate", &DuplicateItems),
                    row("action.trash", &TrashItems),
                    row("action.delete", &DeleteItems),
                    row("action.undo", &Undo),
                    row("action.select_all", &SelectAll),
                    row("action.copy_path", &CopyPath),
                    row("action.properties", &ShowProperties),
                    row("action.terminal", &OpenTerminal),
                ],
            },
            ShortcutGroup {
                title: t!("shortcuts.places").into_owned(),
                shortcuts: vec![
                    row("action.back", &GoBack),
                    row("action.forward", &GoForward),
                    row("action.go_up", &GoUp),
                    row("action.go_home", &GoHome),
                    row("action.go_to_path", &OpenSwitcher),
                    row("action.refresh", &Refresh),
                    row("action.find", &FindFiles),
                    row("action.palette", &OpenSearch),
                ],
            },
            ShortcutGroup {
                title: t!("shortcuts.window").into_owned(),
                shortcuts: vec![
                    row("action.new_tab", &NewTab),
                    row("action.close_tab", &CloseTab),
                    row("action.next_tab", &NextTab),
                    row("action.previous_tab", &PreviousTab),
                    row("action.new_window", &NewWindow),
                    row("view.icons", &ViewIcons),
                    row("view.list", &ViewList),
                    row("view.columns", &ViewColumns),
                    row("view.gallery", &ViewGallery),
                    row("action.show_hidden", &ToggleHidden),
                    row("action.sidebar", &ToggleSidebar),
                    row("settings.title", &OpenSettings),
                    Shortcut::open_sheet(),
                ],
            },
        ];
        open_shortcuts_dialog(groups, window, cx);
    }
}
