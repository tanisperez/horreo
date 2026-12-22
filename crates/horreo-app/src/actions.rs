//! The actions of the app and their keys. The keys of the files work only while the focus is on
//! them (the `Files` context), so typing in a field never deletes nor opens anything.

use gpui_kit::{App, KeyBinding, actions};

actions!(
    horreo,
    [
        /// Goes to the previous place of the tab.
        GoBack,
        GoForward,
        /// Goes to the folder that holds this one.
        GoUp,
        GoHome,
        /// Lists the folder again.
        Refresh,
        NewTab,
        CloseTab,
        NextTab,
        PreviousTab,
        NewWindow,
        ViewIcons,
        ViewList,
        ViewColumns,
        ViewGallery,
        ToggleHidden,
        ToggleSidebar,
        /// Opens the switcher of the title bar, where a path can be typed.
        OpenSwitcher,
        /// Opens the palette of files and actions.
        OpenSearch,
        /// Finds files by name in this folder.
        FindFiles,
        OpenSettings,
        OpenShortcuts,
        ShowWhatsNew,
        CheckForUpdates,
        ConnectToServer,
        /// Opens the selected items.
        OpenItem,
        QuickLook,
        SelectAll,
        CutItems,
        CopyItems,
        PasteItems,
        DuplicateItems,
        RenameItem,
        NewFolder,
        TrashItems,
        /// Deletes for good, after asking.
        DeleteItems,
        Undo,
        CompressItems,
        /// Puts items of the trash back where they were.
        RestoreItems,
        EmptyTrash,
        CopyPath,
        OpenTerminal,
        ShowProperties,
        MoveUp,
        MoveDown,
        MoveLeft,
        MoveRight,
        ExtendUp,
        ExtendDown,
        ExtendLeft,
        ExtendRight,
        MoveFirst,
        MoveLast,
        /// Clears the selection, or closes the search.
        Dismiss,
    ]
);

/// The key context of the files on screen.
pub const FILES: &str = "Files";

/// Registers every key. The hints of the interface read them back ([`crate::views::keys`]).
pub fn bind_keys(cx: &mut App) {
    let files = Some(FILES);
    cx.bind_keys([
        KeyBinding::new("alt-left", GoBack, None),
        KeyBinding::new("alt-right", GoForward, None),
        KeyBinding::new("alt-up", GoUp, None),
        KeyBinding::new("backspace", GoUp, files),
        KeyBinding::new("alt-home", GoHome, None),
        KeyBinding::new("f5", Refresh, None),
        KeyBinding::new("ctrl-r", Refresh, None),
        KeyBinding::new("ctrl-t", NewTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-tab", NextTab, None),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, None),
        KeyBinding::new("ctrl-n", NewWindow, None),
        KeyBinding::new("ctrl-1", ViewIcons, None),
        KeyBinding::new("ctrl-2", ViewList, None),
        KeyBinding::new("ctrl-3", ViewColumns, None),
        KeyBinding::new("ctrl-4", ViewGallery, None),
        KeyBinding::new("ctrl-h", ToggleHidden, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-l", OpenSwitcher, None),
        KeyBinding::new("ctrl-k", OpenSearch, None),
        KeyBinding::new("ctrl-f", FindFiles, None),
        KeyBinding::new("ctrl-,", OpenSettings, None),
        KeyBinding::new(
            telaio_ui::components::OPEN_SHORTCUTS_KEYSTROKE,
            OpenShortcuts,
            None,
        ),
        KeyBinding::new("enter", OpenItem, files),
        KeyBinding::new("space", QuickLook, files),
        KeyBinding::new("ctrl-a", SelectAll, files),
        KeyBinding::new("ctrl-x", CutItems, files),
        KeyBinding::new("ctrl-c", CopyItems, files),
        KeyBinding::new("ctrl-v", PasteItems, files),
        KeyBinding::new("ctrl-d", DuplicateItems, files),
        KeyBinding::new("f2", RenameItem, files),
        KeyBinding::new("ctrl-shift-n", NewFolder, None),
        KeyBinding::new("delete", TrashItems, files),
        KeyBinding::new("shift-delete", DeleteItems, files),
        KeyBinding::new("ctrl-z", Undo, files),
        KeyBinding::new("ctrl-alt-c", CopyPath, None),
        KeyBinding::new("ctrl-alt-t", OpenTerminal, None),
        KeyBinding::new("alt-enter", ShowProperties, files),
        KeyBinding::new("up", MoveUp, files),
        KeyBinding::new("down", MoveDown, files),
        KeyBinding::new("left", MoveLeft, files),
        KeyBinding::new("right", MoveRight, files),
        KeyBinding::new("shift-up", ExtendUp, files),
        KeyBinding::new("shift-down", ExtendDown, files),
        KeyBinding::new("shift-left", ExtendLeft, files),
        KeyBinding::new("shift-right", ExtendRight, files),
        KeyBinding::new("home", MoveFirst, files),
        KeyBinding::new("end", MoveLast, files),
        KeyBinding::new("escape", Dismiss, files),
    ]);
}
