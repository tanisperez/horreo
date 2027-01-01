//! The domain model of Hórreo, with no IO and no gpui: what a folder entry is, how a list is
//! sorted, which names are valid, how a network address is written and where a tab has been.

pub mod address;
pub mod choose;
pub mod crumbs;
pub mod entry;
pub mod history;
pub mod name;
pub mod size;
pub mod sort;

pub use address::{AddressError, Scheme, ServerAddress};
pub use entry::{Entry, EntryKind, FileKind};
pub use history::History;
pub use sort::{SortKey, SortOrder, Sorting, sort_entries};
