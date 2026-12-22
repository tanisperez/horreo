//! Which items are selected, by path: the selection survives sorting and a folder that changes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The selected items, where a range starts and the item the keyboard moves from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    paths: HashSet<PathBuf>,
    anchor: Option<PathBuf>,
    cursor: Option<PathBuf>,
}

impl Selection {
    pub fn contains(&self, path: &Path) -> bool {
        self.paths.contains(path)
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// The item the keyboard moves from.
    pub fn cursor(&self) -> Option<&Path> {
        self.cursor.as_deref()
    }

    /// The only selected item, when there is just one.
    pub fn single(&self) -> Option<&Path> {
        match self.paths.len() {
            1 => self.paths.iter().next().map(PathBuf::as_path),
            _ => None,
        }
    }

    pub fn clear(&mut self) {
        *self = Selection::default();
    }

    /// A click: only this item.
    pub fn only(&mut self, path: &Path) {
        self.set([path.to_path_buf()]);
        self.anchor = Some(path.to_path_buf());
        self.cursor = Some(path.to_path_buf());
    }

    /// Ctrl and a click: adds the item or takes it off.
    pub fn toggle(&mut self, path: &Path) {
        if !self.paths.remove(path) {
            self.paths.insert(path.to_path_buf());
        }
        self.anchor = Some(path.to_path_buf());
        self.cursor = Some(path.to_path_buf());
    }

    /// Shift and a click: everything from the anchor to the item, in the order shown.
    pub fn extend_to<'a>(&mut self, path: &Path, order: impl Iterator<Item = &'a Path> + Clone) {
        let position = |wanted: &Path| order.clone().position(|path| path == wanted);
        let end = position(path);
        let start = self.anchor.as_deref().and_then(position);
        let (Some(start), Some(end)) = (start, end) else {
            self.only(path);
            return;
        };
        let (first, last) = (start.min(end), start.max(end));
        let range = order.clone().skip(first).take(last - first + 1);
        self.set(range.map(Path::to_path_buf));
        self.cursor = Some(path.to_path_buf());
    }

    /// Selects exactly these. The anchor and the cursor stay while they are among them.
    pub fn set(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        self.paths = paths.into_iter().collect();
        let kept =
            |path: &Option<PathBuf>| path.as_ref().is_some_and(|path| self.paths.contains(path));
        if !kept(&self.anchor) {
            self.anchor = self.paths.iter().min().cloned();
        }
        if !kept(&self.cursor) {
            self.cursor.clone_from(&self.anchor);
        }
    }

    /// Forgets what is no longer in the folder.
    pub fn retain(&mut self, exists: impl Fn(&Path) -> bool) {
        self.paths.retain(|path| exists(path));
        self.anchor = self.anchor.take().filter(|path| exists(path));
        self.cursor = self.cursor.take().filter(|path| exists(path));
    }

    /// The selected items in the order shown.
    pub fn ordered<'a>(&self, order: impl Iterator<Item = &'a Path>) -> Vec<PathBuf> {
        order
            .filter(|path| self.contains(path))
            .map(Path::to_path_buf)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const ORDER: [&str; 5] = ["a", "b", "c", "d", "e"];

    fn order() -> impl Iterator<Item = &'static Path> + Clone {
        ORDER.iter().map(Path::new)
    }

    fn selected(selection: &Selection) -> Vec<String> {
        selection
            .ordered(order())
            .iter()
            .map(|path| path.display().to_string())
            .collect()
    }

    #[test]
    fn a_range_grows_and_shrinks_from_the_same_item() {
        let mut selection = Selection::default();
        selection.only(Path::new("c"));
        selection.extend_to(Path::new("e"), order());
        assert_eq!(selected(&selection), ["c", "d", "e"]);
        selection.extend_to(Path::new("b"), order());
        assert_eq!(selected(&selection), ["b", "c"]);
        assert_eq!(selection.cursor(), Some(Path::new("b")));
    }

    #[test]
    fn control_adds_and_takes_off() {
        let mut selection = Selection::default();
        selection.only(Path::new("a"));
        selection.toggle(Path::new("d"));
        selection.toggle(Path::new("a"));
        assert_eq!(selection.single(), Some(Path::new("d")));
        selection.toggle(Path::new("d"));
        assert!(selection.is_empty());
    }

    #[test]
    fn a_range_without_a_start_is_a_click() {
        let mut selection = Selection::default();
        selection.extend_to(Path::new("c"), order());
        assert_eq!(selected(&selection), ["c"]);
    }

    #[test]
    fn what_disappears_is_not_selected() {
        let mut selection = Selection::default();
        selection.only(Path::new("a"));
        selection.extend_to(Path::new("c"), order());
        selection.retain(|path| path != Path::new("a"));
        assert_eq!(selected(&selection), ["b", "c"]);
        selection.extend_to(Path::new("e"), order());
        assert_eq!(
            selected(&selection),
            ["e"],
            "the start of the range is gone"
        );
    }
}
