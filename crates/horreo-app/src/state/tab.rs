//! One tab: where it is, what the folder has, how it is shown and what is selected. Listing the
//! disk is up to the view, which gives the result to [`Tab::set_entries`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use horreo_core::choose::Wanted;
use horreo_core::{Entry, History, Sorting, sort_entries};

use super::place::Place;
use super::selection::Selection;
use super::settings::ViewMode;

/// How the listing of the place went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// The first listing runs. A refresh keeps showing what there was.
    Loading(Opening),
    Ready,
    /// The folder could not be read, with the explanation of the system.
    Failed(String),
}

/// What a place that is opening shows, which depends on how long it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// Nothing: most folders open before anyone would see it.
    Quiet,
    /// That it is opening.
    Shown,
    /// Also how many items are read of how many, once it is known, and a way out.
    Slow(Option<(usize, usize)>),
}

impl Opening {
    /// Until this moment a place that opens shows nothing.
    pub const SHOWN_AFTER: Duration = Duration::from_millis(300);
    const SLOW_AFTER: Duration = Duration::from_secs(3);

    fn after(elapsed: Duration, progress: Option<(usize, usize)>) -> Self {
        if elapsed < Self::SHOWN_AFTER {
            Opening::Quiet
        } else if elapsed < Self::SLOW_AFTER {
            Opening::Shown
        } else {
            Opening::Slow(progress)
        }
    }
}

/// One row of the list view, or one item of the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub entry: Arc<Entry>,
    /// How deep it is under expanded folders.
    pub depth: usize,
}

/// The listing that runs, so that a large folder is not read twice at the same time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    None,
    /// Of this [`Tab::generation`].
    One(u64),
    /// As above, and something changed since it started.
    Outdated(u64),
}

/// A tab.
pub struct Tab {
    pub id: u64,
    history: History<Place>,
    pub view: ViewMode,
    sorting: Sorting,
    show_hidden: bool,
    /// Only these are shown, while another program waits for a file.
    wanted: Option<Wanted>,
    pub listing: Listing,
    /// Changes with every place, so a listing that arrives late is recognized.
    pub generation: u64,
    reading: Reading,
    entries: Vec<Arc<Entry>>,
    /// The items of other folders on screen: the expanded ones and the columns.
    folders: HashMap<PathBuf, Vec<Arc<Entry>>>,
    /// What the columns show of [`Self::folders`]: without the hidden ones unless asked for.
    visible_folders: HashMap<PathBuf, Rc<Vec<Arc<Entry>>>>,
    expanded: HashSet<PathBuf>,
    rows: Rc<Vec<Row>>,
    pub selection: Selection,
    /// The view to go back to when the search ends. The entries are its matches meanwhile.
    searching: Option<ViewMode>,
    /// What to select as soon as it is listed: a new folder, a pasted file, the folder left.
    pending: Vec<PathBuf>,
}

impl Tab {
    pub fn new(id: u64, place: Place, view: ViewMode, sorting: Sorting, show_hidden: bool) -> Self {
        Tab {
            id,
            history: History::new(place),
            view,
            sorting,
            show_hidden,
            wanted: None,
            listing: Listing::Loading(Opening::Quiet),
            generation: 0,
            reading: Reading::default(),
            entries: Vec::new(),
            folders: HashMap::new(),
            visible_folders: HashMap::new(),
            expanded: HashSet::new(),
            rows: Rc::default(),
            selection: Selection::default(),
            searching: None,
            pending: Vec::new(),
        }
    }

    /// The matches of a search take the place of the files, in a list.
    pub fn start_search(&mut self) {
        if self.searching.is_none() {
            self.searching = Some(self.view);
            self.view = ViewMode::List;
            self.entered();
            self.set_entries(Vec::new(), None);
        }
    }

    /// Back to the files, which must be listed again.
    pub fn end_search(&mut self) {
        if let Some(view) = self.searching.take() {
            self.view = view;
            self.entered();
        }
    }

    pub fn is_searching(&self) -> bool {
        self.searching.is_some()
    }

    pub fn place(&self) -> &Place {
        self.history.current()
    }

    pub fn can_go_back(&self) -> bool {
        self.history.can_go_back()
    }

    pub fn can_go_forward(&self) -> bool {
        self.history.can_go_forward()
    }

    /// Goes to another place. Returns whether it changed, and then it must be listed.
    pub fn go(&mut self, place: Place) -> bool {
        self.end_search();
        let left = self.place().folder().map(Path::to_path_buf);
        let moved = self.history.go(place);
        // The folder left may be a column now: what it has is already known.
        if let Some(left) = left.filter(|_| moved && self.listing == Listing::Ready) {
            let entries = std::mem::take(&mut self.entries);
            self.folders.insert(left, entries);
        }
        if moved {
            self.entered();
        }
        moved
    }

    /// Puts another place where this one is, which Back does not go to: a server that turned out to
    /// be a folder.
    pub fn replace(&mut self, place: Place) {
        let opening =
            matches!(self.listing, Listing::Loading(opening) if opening != Opening::Quiet);
        self.history.replace(place);
        self.entered();
        // For the user it is still the same place that opens.
        if opening {
            self.listing = Listing::Loading(Opening::Shown);
        }
    }

    /// Back or forward. The folder left is selected when it is inside the one shown.
    pub fn step(&mut self, forward: bool) -> bool {
        self.end_search();
        let left = self.place().folder().map(Path::to_path_buf);
        let moved = match forward {
            true => self.history.go_forward(),
            false => self.history.go_back(),
        };
        if moved {
            self.entered();
            self.select_when_listed(left.into_iter().collect());
        }
        moved
    }

    /// The folder that holds this one, going to which selects it.
    pub fn parent(&self) -> Option<PathBuf> {
        self.place()
            .folder()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
    }

    fn entered(&mut self) {
        self.generation += 1;
        self.listing = Listing::Loading(Opening::Quiet);
        self.entries.clear();
        self.expanded.clear();
        self.selection.clear();
        self.pending.clear();
        self.rebuild();
    }

    /// The place has been opening for `elapsed`. False when it no longer opens.
    pub fn keep_opening(&mut self, elapsed: Duration, progress: Option<(usize, usize)>) -> bool {
        let opens = matches!(self.listing, Listing::Loading(_));
        if opens {
            self.listing = Listing::Loading(Opening::after(elapsed, progress));
        }
        opens
    }

    /// Whether a listing of this place runs.
    pub fn is_reading(&self) -> bool {
        matches!(self.reading, Reading::One(of) | Reading::Outdated(of) if of == self.generation)
    }

    /// Asks to list the place. False when a listing runs already: it is repeated when it ends.
    pub fn start_reading(&mut self) -> bool {
        let start = !self.is_reading();
        self.reading = match start {
            true => Reading::One(self.generation),
            false => Reading::Outdated(self.generation),
        };
        start
    }

    /// The listing ended. True when it must run again.
    pub fn end_reading(&mut self) -> bool {
        matches!(std::mem::take(&mut self.reading), Reading::Outdated(_))
    }

    pub fn select_when_listed(&mut self, paths: Vec<PathBuf>) {
        self.pending = paths;
        self.apply_pending();
    }

    fn apply_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let found: Vec<PathBuf> = self
            .rows
            .iter()
            .map(|row| &row.entry.path)
            .filter(|path| self.pending.contains(path))
            .cloned()
            .collect();
        if !found.is_empty() {
            self.pending.clear();
            self.selection.set(found);
        }
    }

    /// Whether something was asked to be selected and is not listed yet.
    pub fn is_selecting(&self) -> bool {
        !self.pending.is_empty()
    }

    /// The items of the place, just listed. `sorted` is how they already are.
    pub fn set_entries(&mut self, mut entries: Vec<Arc<Entry>>, sorted: Option<Sorting>) {
        if sorted != Some(self.sorting) {
            sort_entries(&mut entries, self.sorting);
        }
        self.entries = entries;
        self.listing = Listing::Ready;
        self.rebuild();
    }

    pub fn set_failed(&mut self, message: String) {
        self.listing = Listing::Failed(message);
        self.entries.clear();
        self.rebuild();
    }

    /// The items of an expanded folder or of a column.
    pub fn set_folder(
        &mut self,
        folder: PathBuf,
        mut entries: Vec<Arc<Entry>>,
        sorted: Option<Sorting>,
    ) {
        if sorted != Some(self.sorting) {
            sort_entries(&mut entries, self.sorting);
        }
        self.folders.insert(folder, entries);
        self.rebuild();
    }

    /// The visible items of a folder of [`Tab::set_folder`]. Cheap to clone.
    pub fn folder(&self, folder: &Path) -> Option<Rc<Vec<Arc<Entry>>>> {
        self.visible_folders.get(folder).cloned()
    }

    /// Forgets the folders that are no longer on screen.
    pub fn keep_folders(&mut self, shown: &[PathBuf]) {
        self.folders.retain(|folder, _| shown.contains(folder));
        self.visible_folders
            .retain(|folder, _| shown.contains(folder));
    }

    fn visible<'a>(
        &'a self,
        entries: &'a [Arc<Entry>],
    ) -> impl Iterator<Item = &'a Arc<Entry>> + use<'a> {
        let (hidden, wanted) = (self.show_hidden, self.wanted.as_ref());
        entries.iter().filter(move |entry| {
            (hidden || !entry.hidden) && wanted.is_none_or(|wanted| wanted.accepts(entry))
        })
    }

    pub fn is_expanded(&self, folder: &Path) -> bool {
        self.expanded.contains(folder)
    }

    /// Opens or closes a folder in the list view. Returns it when it has to be listed.
    pub fn toggle_expanded(&mut self, folder: &Path) -> Option<PathBuf> {
        if self.expanded.remove(folder) {
            self.rebuild();
            return None;
        }
        self.expanded.insert(folder.to_path_buf());
        self.rebuild();
        Some(folder.to_path_buf())
    }

    /// Every folder on screen, to list again and to watch. `columns` are the ones of the column
    /// view, which the view works out.
    pub fn shown_folders(&self, columns: &[PathBuf]) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .place()
            .folder()
            .map(Path::to_path_buf)
            .into_iter()
            .collect();
        match self.view {
            ViewMode::List => folders.extend(self.expanded.iter().cloned()),
            ViewMode::Columns => folders.extend(columns.iter().cloned()),
            ViewMode::Icons | ViewMode::Gallery => {}
        }
        folders
    }

    pub fn sorting(&self) -> Sorting {
        self.sorting
    }

    pub fn set_sorting(&mut self, sorting: Sorting) {
        self.sorting = sorting;
        self.sort();
    }

    pub fn set_show_hidden(&mut self, show: bool) {
        self.show_hidden = show;
        self.rebuild();
    }

    pub fn set_wanted(&mut self, wanted: Wanted) {
        self.wanted = Some(wanted);
        self.rebuild();
    }

    pub fn set_view(&mut self, view: ViewMode) {
        self.view = view;
        self.rebuild();
    }

    fn sort(&mut self) {
        sort_entries(&mut self.entries, self.sorting);
        for entries in self.folders.values_mut() {
            sort_entries(entries, self.sorting);
        }
        self.rebuild();
    }

    /// What is shown, in order. Cheap to clone.
    pub fn rows(&self) -> Rc<Vec<Row>> {
        self.rows.clone()
    }

    fn rebuild(&mut self) {
        self.visible_folders = match self.view {
            ViewMode::Columns => self
                .folders
                .iter()
                .map(|(folder, entries)| {
                    let visible = self.visible(entries).cloned().collect();
                    (folder.clone(), Rc::new(visible))
                })
                .collect(),
            _ => HashMap::new(),
        };
        let mut rows = Vec::with_capacity(self.entries.len());
        self.append(&self.entries, 0, &mut rows);
        self.rows = Rc::new(rows);
        if self.listing == Listing::Ready && !self.selection.is_empty() {
            let shown: HashSet<&Path> = self
                .rows
                .iter()
                .map(|row| row.entry.path.as_path())
                .collect();
            self.selection.retain(|path| shown.contains(path));
        }
        self.apply_pending();
    }

    fn append(&self, entries: &[Arc<Entry>], depth: usize, rows: &mut Vec<Row>) {
        for entry in self.visible(entries) {
            rows.push(Row {
                entry: Arc::clone(entry),
                depth,
            });
            if self.view == ViewMode::List
                && self.expanded.contains(&entry.path)
                && let Some(children) = self.folders.get(&entry.path)
            {
                self.append(children, depth + 1, rows);
            }
        }
    }

    fn order(&self) -> impl Iterator<Item = &Path> + Clone {
        self.rows.iter().map(|row| row.entry.path.as_path())
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.order().position(|shown| shown == path)
    }

    /// The row the keyboard is on.
    pub fn cursor(&self) -> Option<usize> {
        self.selection.cursor().and_then(|path| self.index_of(path))
    }

    /// A click on an item, with Ctrl or Shift.
    pub fn click(&mut self, path: &Path, toggle: bool, extend: bool) {
        let rows = self.rows.clone();
        let order = rows.iter().map(|row| row.entry.path.as_path());
        match (toggle, extend) {
            (_, true) => self.selection.extend_to(path, order),
            (true, false) => self.selection.toggle(path),
            (false, false) => self.selection.only(path),
        }
    }

    /// Moves the cursor `delta` items and returns where it is now. With nothing selected it goes
    /// to the first one.
    pub fn move_cursor(&mut self, delta: isize, extend: bool) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        let index = match self.cursor() {
            Some(index) => index.saturating_add_signed(delta).min(last),
            None if delta < 0 => last,
            None => 0,
        };
        let path = self.rows[index].entry.path.clone();
        self.click(&path, false, extend);
        Some(index)
    }

    pub fn select_all(&mut self) {
        let all: Vec<PathBuf> = self.order().map(Path::to_path_buf).collect();
        self.selection.set(all);
    }

    /// The selected items, in order.
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selection.ordered(self.order())
    }

    pub fn selected_entries(&self) -> Vec<Arc<Entry>> {
        self.rows
            .iter()
            .filter(|row| self.selection.contains(&row.entry.path))
            .map(|row| row.entry.clone())
            .collect()
    }

    /// The first item after the cursor whose name starts with `text`, going around: typing goes to
    /// a file. With more than one letter the cursor itself still counts.
    pub fn find_by_prefix(&self, text: &str) -> Option<usize> {
        let text = text.to_lowercase();
        let count = self.rows.len();
        let start = self
            .cursor()
            .map_or(0, |cursor| match text.chars().count() {
                0 | 1 => cursor + 1,
                _ => cursor,
            });
        (0..count).map(|step| (start + step) % count).find(|index| {
            self.rows[*index]
                .entry
                .name
                .to_lowercase()
                .starts_with(&text)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use horreo_core::{EntryKind, SortKey};
    use pretty_assertions::assert_eq;

    use super::*;

    fn entry(path: &str, kind: EntryKind) -> Arc<Entry> {
        let path = PathBuf::from(path);
        let name = horreo_core::crumbs::name_of(&path);
        Arc::new(Entry {
            hidden: name.starts_with('.'),
            name,
            path,
            kind,
            size: None,
            modified: None,
            symlink: false,
        })
    }

    fn tab(view: ViewMode) -> Tab {
        let place = Place::Folder("/x".into());
        let mut tab = Tab::new(1, place, view, Sorting::default(), false);
        tab.set_entries(
            vec![
                entry("/x/b.txt", EntryKind::File),
                entry("/x/.hidden", EntryKind::File),
                entry("/x/Docs", EntryKind::Folder),
                entry("/x/a.txt", EntryKind::File),
            ],
            None,
        );
        tab
    }

    fn names(tab: &Tab) -> Vec<String> {
        tab.rows()
            .iter()
            .map(|row| format!("{}{}", " ".repeat(row.depth), row.entry.name))
            .collect()
    }

    #[test]
    fn a_place_is_read_once_at_a_time() {
        let mut tab = Tab::new(
            0,
            Place::Folder("/x".into()),
            ViewMode::List,
            Sorting::default(),
            false,
        );
        assert!(tab.start_reading());
        assert!(!tab.start_reading(), "it already runs");
        assert!(tab.end_reading(), "something changed meanwhile");
        assert!(tab.start_reading());
        // Another place does not wait for the listing of this one.
        tab.go(Place::Folder("/y".into()));
        assert!(!tab.is_reading());
        assert!(tab.start_reading());
        assert!(!tab.end_reading());
    }

    #[test]
    fn an_expanded_folder_shows_its_items_only_in_the_list() {
        let mut tab = tab(ViewMode::List);
        assert_eq!(names(&tab), ["Docs", "a.txt", "b.txt"]);
        let docs = tab.toggle_expanded(Path::new("/x/Docs")).unwrap();
        tab.set_folder(docs, vec![entry("/x/Docs/c.txt", EntryKind::File)], None);
        assert_eq!(names(&tab), ["Docs", " c.txt", "a.txt", "b.txt"]);
        tab.set_view(ViewMode::Icons);
        assert_eq!(names(&tab), ["Docs", "a.txt", "b.txt"]);
        tab.set_view(ViewMode::List);
        assert_eq!(tab.toggle_expanded(Path::new("/x/Docs")), None);
        assert_eq!(names(&tab), ["Docs", "a.txt", "b.txt"]);
    }

    #[test]
    fn a_search_takes_the_place_of_the_files_until_it_ends() {
        let mut tab = tab(ViewMode::Icons);
        tab.start_search();
        assert_eq!((tab.view, tab.rows().len()), (ViewMode::List, 0));
        tab.set_entries(vec![entry("/x/Docs/deep.txt", EntryKind::File)], None);
        assert_eq!(tab.rows().len(), 1);
        tab.go(Place::Folder("/x/Docs".into()));
        assert!(!tab.is_searching());
        assert_eq!(tab.view, ViewMode::Icons);
    }

    #[test]
    fn a_column_keeps_what_its_folder_had() {
        let mut tab = tab(ViewMode::Columns);
        tab.go(Place::Folder("/x/Docs".into()));
        let column = tab.folder(Path::new("/x")).unwrap();
        let names: Vec<&str> = column.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Docs", "a.txt", "b.txt"]);
        tab.keep_folders(&["/x/Docs".into()]);
        assert!(tab.folder(Path::new("/x")).is_none());
    }

    #[test]
    fn hidden_items_are_not_selected_when_they_stop_showing() {
        let mut tab = tab(ViewMode::Icons);
        tab.set_show_hidden(true);
        assert_eq!(tab.rows().len(), 4);
        tab.select_all();
        tab.set_show_hidden(false);
        assert_eq!(tab.selection.len(), 3);
    }

    #[test]
    fn going_back_selects_the_folder_that_was_left() {
        let mut tab = tab(ViewMode::Icons);
        assert!(tab.go(Place::Folder("/x/Docs".into())));
        assert_eq!(tab.listing, Listing::Loading(Opening::Quiet));
        assert!(tab.step(false));
        tab.set_entries(
            vec![
                entry("/x/Docs", EntryKind::Folder),
                entry("/x/a.txt", EntryKind::File),
            ],
            None,
        );
        assert_eq!(tab.selected_paths(), [Path::new("/x/Docs")]);
        assert!(!tab.is_selecting());
    }

    #[test]
    fn a_place_that_takes_long_tells_more_and_more() {
        let mut tab = tab(ViewMode::Icons);
        let (short, long) = (Duration::from_millis(500), Duration::from_secs(5));
        assert!(!tab.keep_opening(long, None), "it is listed");
        assert_eq!(tab.listing, Listing::Ready);
        tab.go(Place::Folder("/x/Docs".into()));
        assert!(tab.keep_opening(Duration::ZERO, None));
        assert_eq!(tab.listing, Listing::Loading(Opening::Quiet));
        tab.keep_opening(short, Some((1, 9)));
        assert_eq!(tab.listing, Listing::Loading(Opening::Shown));
        tab.keep_opening(long, Some((2, 9)));
        assert_eq!(tab.listing, Listing::Loading(Opening::Slow(Some((2, 9)))));
        tab.replace(Place::Folder("/y".into()));
        assert_eq!(tab.listing, Listing::Loading(Opening::Shown));
        tab.go(Place::Folder("/z".into()));
        assert_eq!(tab.listing, Listing::Loading(Opening::Quiet));
    }

    #[test]
    fn the_keyboard_moves_and_stops_at_the_ends() {
        let mut tab = tab(ViewMode::Icons);
        assert_eq!(tab.move_cursor(1, false), Some(0), "nothing was selected");
        assert_eq!(tab.move_cursor(1, true), Some(1));
        assert_eq!(tab.move_cursor(9, true), Some(2));
        assert_eq!(tab.selection.len(), 3);
        assert_eq!(tab.move_cursor(-9, false), Some(0));
        assert_eq!(tab.selection.len(), 1);
    }

    #[test]
    fn typing_goes_to_the_next_name_that_starts_so() {
        let mut tab = tab(ViewMode::Icons);
        assert_eq!(tab.find_by_prefix("A"), Some(1));
        tab.move_cursor(0, false);
        tab.click(Path::new("/x/a.txt"), false, false);
        assert_eq!(tab.find_by_prefix("a"), Some(1), "around to itself");
        assert_eq!(tab.find_by_prefix("a."), Some(1));
        assert_eq!(tab.find_by_prefix("z"), None);
    }

    #[test]
    fn the_selection_survives_another_order() {
        let mut tab = tab(ViewMode::List);
        tab.click(Path::new("/x/b.txt"), false, false);
        tab.set_sorting(Sorting::default().toggled(SortKey::Name));
        assert_eq!(names(&tab), ["Docs", "b.txt", "a.txt"]);
        assert_eq!(tab.cursor(), Some(1));
    }
}
