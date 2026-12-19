//! Back and forward over places visited, like a browser's history.

#[derive(Clone, Debug)]
pub struct History<T> {
    items: Vec<T>,
    at: usize,
    cap: usize,
}

impl<T: PartialEq + Clone> History<T> {
    pub fn new(cap: usize) -> History<T> {
        History {
            items: Vec::new(),
            at: 0,
            cap: cap.max(2),
        }
    }
    /// Records a new place. Visiting the current place again records nothing; a new place drops the forward list.
    pub fn push(&mut self, place: T) {
        if self.items.get(self.at) == Some(&place) {
            return;
        }
        if !self.items.is_empty() {
            self.items.truncate(self.at + 1);
        }
        self.items.push(place);
        if self.items.len() > self.cap {
            self.items.remove(0);
        }
        self.at = self.items.len() - 1;
    }
    /// Replaces the current place without adding a step (for changes that should not be separate stops).
    pub fn amend(&mut self, place: T) {
        match self.items.get_mut(self.at) {
            Some(cur) => *cur = place,
            None => self.push(place),
        }
    }
    /// Rewrites every place (after what they name was renumbered); places that no longer exist are dropped.
    pub fn remap(&mut self, mut f: impl FnMut(&T) -> Option<T>) {
        let mut at = 0;
        let mut out = Vec::with_capacity(self.items.len());
        for (i, item) in self.items.iter().enumerate() {
            if let Some(new) = f(item)
                && out.last() != Some(&new)
            {
                out.push(new);
            }
            if i == self.at {
                at = out.len().saturating_sub(1);
            }
        }
        self.items = out;
        self.at = at;
    }
    pub fn can_back(&self) -> bool {
        self.at > 0
    }
    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.items.len()
    }
    pub fn back(&mut self) -> Option<&T> {
        if !self.can_back() {
            return None;
        }
        self.at -= 1;
        self.items.get(self.at)
    }
    pub fn forward(&mut self) -> Option<&T> {
        if !self.can_forward() {
            return None;
        }
        self.at += 1;
        self.items.get(self.at)
    }
    pub fn current(&self) -> Option<&T> {
        self.items.get(self.at)
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_and_forward_walk_the_visited_places() {
        let mut h = History::new(10);
        assert!(h.back().is_none() && h.forward().is_none());
        for p in [1, 2, 3] {
            h.push(p);
        }
        h.push(3);
        assert_eq!(h.len(), 3);
        assert_eq!(h.back(), Some(&2));
        assert_eq!(h.back(), Some(&1));
        assert!(h.back().is_none());
        assert_eq!(h.forward(), Some(&2));
        h.push(9);
        assert!(!h.can_forward());
        assert_eq!(h.back(), Some(&2));
        assert_eq!(h.forward(), Some(&9));
    }

    #[test]
    fn the_oldest_places_fall_off_and_amend_adds_no_step() {
        let mut h = History::new(3);
        for p in 0..6 {
            h.push(p);
        }
        assert_eq!(h.len(), 3);
        h.amend(50);
        assert_eq!((h.len(), h.current()), (3, Some(&50)));
        assert_eq!(h.back(), Some(&4));
        assert_eq!(h.back(), Some(&3));
        assert!(h.back().is_none());
    }
}
