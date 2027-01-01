//! Every size of the app, listed in `docs/design-system.md`. Views read sizes only from here or
//! from telaio.

pub use telaio_ui::metrics::*;

pub const TITLE_BAR_HEIGHT: f32 = 40.0;
pub const LOGO_SIZE: f32 = 18.0;
/// Side of an icon button of the title bar, and of its icon.
pub const TITLE_BUTTON: f32 = 26.0;
pub const TITLE_BUTTON_ICON: f32 = 15.0;
/// Room between the buttons of the folder, and between them and the views.
pub const TITLE_ACTIONS_GAP: f32 = 8.0;
pub const TITLE_VIEWS_GAP: f32 = 12.0;
/// Widest the name of the place can be in the title bar.
pub const SWITCHER_NAME_MAX: f32 = 220.0;
pub const SEARCH_TRIGGER_WIDTH: f32 = 360.0;
pub const SEARCH_TRIGGER_HEIGHT: f32 = 26.0;
/// Narrowest window with the search box in the middle. Under it the box is a button.
pub const SEARCH_TRIGGER_MIN_WINDOW: f32 = 1080.0;

/// The window that chooses files for another program: its size, its bar, and the room that its
/// shorter title bar leaves.
pub const CHOOSER_SIZE: (f32, f32) = (1040.0, 668.0);
pub const CHOOSER_BAR_PADDING: f32 = 11.0;
pub const CHOOSER_GAP: f32 = 10.0;
pub const CHOOSER_TYPES_WIDTH: f32 = 220.0;
pub const CHOOSER_SEARCH_MIN_WINDOW: f32 = 1000.0;
pub const CHOOSER_PLACE_MAX: f32 = 110.0;

pub const SIDEBAR_WIDTH: f32 = 216.0;
pub const SIDEBAR_WIDTH_MIN: f32 = 168.0;
pub const SIDEBAR_WIDTH_MAX: f32 = 360.0;
pub const SIDEBAR_ROW_HEIGHT: f32 = 26.0;
pub const SIDEBAR_ICON: f32 = 14.0;

pub const STATUS_BAR_HEIGHT: f32 = 30.0;
pub const STATUS_CONTROL_HEIGHT: f32 = 22.0;
pub const STATUS_TOGGLE_HEIGHT: f32 = 24.0;
pub const STATUS_SLIDER_WIDTH: f32 = 88.0;

/// The icon view: the room around the icon inside its cell, the height the name needs under it,
/// and the gaps between cells.
pub const CELL_SIDE_ROOM: f32 = 56.0;
pub const CELL_NAME_ROOM: f32 = 58.0;
pub const CELL_GAP_X: f32 = 11.0;
pub const CELL_GAP_Y: f32 = 6.0;
pub const GRID_PADDING_X: f32 = 16.0;
pub const GRID_PADDING_Y: f32 = 14.0;
pub const CELL_TEXT_SIZE: f32 = 12.5;

pub const TRANSFERS_WIDTH: f32 = 400.0;
pub const CONFLICT_WIDTH: f32 = 560.0;
pub const CONFLICT_ICON: f32 = 52.0;

/// The column view and the preview of its last column.
pub const COLUMN_WIDTH: f32 = 212.0;
pub const COLUMN_WIDTH_MIN: f32 = 120.0;
pub const COLUMN_WIDTH_MAX: f32 = 640.0;
pub const COLUMN_PADDING: f32 = 6.0;
pub const COLUMN_ROW_HEIGHT: f32 = 26.0;
pub const PREVIEW_WIDTH_MIN: f32 = 348.0;
pub const PREVIEW_HEIGHT: f32 = 220.0;
pub const PREVIEW_PADDING: f32 = 24.0;
pub const PREVIEW_ICON: f32 = 128.0;
pub const PREVIEW_LABEL_WIDTH: f32 = 88.0;

/// The gallery.
pub const GALLERY_INFO_WIDTH: f32 = 248.0;
pub const GALLERY_STRIP_HEIGHT: f32 = 94.0;
pub const GALLERY_STRIP_PADDING: f32 = 12.0;
pub const GALLERY_CELL: f32 = 78.0;
pub const GALLERY_CELL_GAP: f32 = 8.0;
pub const GALLERY_ICON: f32 = 62.0;
pub const GALLERY_PADDING: f32 = 32.0;

pub const QUICK_LOOK_WIDTH: f32 = 820.0;
pub const QUICK_LOOK_HEIGHT: f32 = 600.0;
pub const CONNECT_WIDTH: f32 = 560.0;
pub const CONNECT_LIST_HEIGHT: f32 = 150.0;
pub const FIND_BAR_HEIGHT: f32 = 44.0;
pub const WHATS_NEW_WIDTH: f32 = 760.0;
pub const WHATS_NEW_HEIGHT: f32 = 620.0;
pub const PROPERTIES_WIDTH: f32 = 440.0;
/// The list of applications, beside its label.
#[cfg(target_os = "linux")]
pub const PROPERTIES_SELECT_WIDTH: f32 = 300.0;

/// The circle of a place that is opening.
pub const OPENING_SPINNER_SIZE: f32 = 28.0;

/// The folder of a match, in the list of a search.
pub const LIST_FOLDER_WIDTH: f32 = 220.0;

/// The list view.
pub const LIST_ROW_HEIGHT: f32 = 30.0;
pub const LIST_HEADER_HEIGHT: f32 = 32.0;
pub const LIST_PADDING: f32 = 8.0;
pub const LIST_CELL_PADDING: f32 = 12.0;
pub const LIST_ICON: f32 = 18.0;
pub const LIST_INDENT: f32 = 18.0;
pub const LIST_CHEVRON: f32 = 12.0;
pub const LIST_DATE_WIDTH: f32 = 168.0;
pub const LIST_SIZE_WIDTH: f32 = 96.0;
pub const LIST_KIND_WIDTH: f32 = 168.0;
/// The narrowest the lines of the header make a column, and the name.
pub const LIST_COLUMN_MIN: f32 = 72.0;
pub const LIST_NAME_MIN: f32 = 140.0;
/// Room above and below those lines.
pub const LIST_LINE_INSET: f32 = 8.0;
/// The field where a name is typed.
pub const RENAME_HEIGHT: f32 = 24.0;
pub const RENAME_PADDING: f32 = 6.0;
/// Narrowest list that still shows the type column, and the date one.
pub const LIST_KIND_MIN: f32 = 640.0;
pub const LIST_DATE_MIN: f32 = 440.0;
