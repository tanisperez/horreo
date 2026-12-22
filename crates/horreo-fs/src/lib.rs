//! What Hórreo does on the disk. Everything blocks: the app calls it on a background executor. A
//! network folder is a path like any other, mounted by GVfs on Linux and by Windows itself.

pub mod archive;
pub mod details;
pub mod edit;
pub mod list;
pub mod places;
pub mod search;
pub mod transfer;
pub mod trash_bin;
pub mod watch;

pub use list::read_folder;
pub use transfer::{Action, Choice, Conflict, Control, Report, Request, transfer};
