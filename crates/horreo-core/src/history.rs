//! Where a tab has been: Back and Forward, as in a browser.

/// A list of visited places with the current one. It is never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History<T> {
    back: Vec<T>,
    current: T,
    forward: Vec<T>,
}

/// Places kept behind the current one.
const LIMIT: usize = 100;

impl<T: PartialEq> History<T> {
    pub fn new(current: T) -> Self {
        History {
            back: Vec::new(),
            current,
            forward: Vec::new(),
        }
    }

    pub fn current(&self) -> &T {
        &self.current
    }

    /// Goes to a new place, which forgets the ones ahead. Going where the tab already is does
    /// nothing and returns `false`.
    pub fn go(&mut self, place: T) -> bool {
        if place == self.current {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.current, place));
        if self.back.len() > LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
        true
    }

    /// Changes the current place without keeping it behind.
    pub fn replace(&mut self, place: T) {
        self.current = place;
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Returns whether there was somewhere to go.
    pub fn go_back(&mut self) -> bool {
        let Some(place) = self.back.pop() else {
            return false;
        };
        self.forward
            .push(std::mem::replace(&mut self.current, place));
        true
    }

    /// Returns whether there was somewhere to go.
    pub fn go_forward(&mut self) -> bool {
        let Some(place) = self.forward.pop() else {
            return false;
        };
        self.back.push(std::mem::replace(&mut self.current, place));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_walk_the_same_places() {
        let mut history = History::new("home");
        assert!(!history.go_back());
        history.go("docs");
        history.go("trips");
        assert!(history.go_back());
        assert_eq!(history.current(), &"docs");
        assert!(history.go_forward());
        assert_eq!(history.current(), &"trips");
        assert!(!history.can_go_forward());
    }

    #[test]
    fn a_new_place_forgets_the_ones_ahead() {
        let mut history = History::new("home");
        history.go("docs");
        history.go_back();
        history.go("music");
        assert!(!history.can_go_forward());
        assert!(!history.go("music"), "already there");
        history.go_back();
        assert_eq!(history.current(), &"home");
    }

    #[test]
    fn the_oldest_places_are_dropped() {
        let mut history = History::new(0);
        for place in 1..=LIMIT + 5 {
            history.go(place);
        }
        while history.go_back() {}
        assert_eq!(history.current(), &5);
    }
}
