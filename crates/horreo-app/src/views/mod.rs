//! The views. `root` holds the state and the frame of the window; each other module adds one part
//! of it to `AppView`.

mod content;
mod grid;
mod item_icon;
mod keys;
mod list;
mod logo;
mod navigation;
mod root;
mod sidebar;
mod status_bar;
mod tabs;
mod thumbnails;
mod title_bar;
mod update;

pub use root::AppView;
