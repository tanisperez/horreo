//! The views. `root` holds the state and the frame of the window; each other module adds one part
//! of it to `AppView`.

mod columns;
mod conflict;
mod content;
mod dragging;
mod gallery;
mod grid;
mod item_icon;
mod item_menu;
mod keys;
mod list;
mod logo;
mod navigation;
mod operations;
mod preview;
mod properties;
mod quick_look;
mod root;
mod sidebar;
mod status_bar;
mod tabs;
mod thumbnails;
mod title_bar;
mod transfers;
mod update;

pub use root::AppView;
