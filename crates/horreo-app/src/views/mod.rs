//! The views. `root` holds the state and the frame of the window; each other module adds one part
//! of it to `AppView`.

mod band;
mod chooser;
mod columns;
mod conflict;
mod content;
mod dragging;
mod find;
mod gallery;
mod grid;
mod item_icon;
mod item_menu;
mod keys;
mod list;
mod logo;
mod navigation;
mod network;
mod opener;
mod operations;
mod palette;
mod preview;
mod properties;
mod quick_look;
mod root;
mod settings;
mod shortcuts;
mod sidebar;
mod status_bar;
mod tabs;
mod thumbnails;
mod title_bar;
mod transfers;
mod update;
mod whats_new;

pub use root::AppView;
