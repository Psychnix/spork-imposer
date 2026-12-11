// SPDX-License-Identifier: GPL-3.0-or-later

//! The queue of the tile service: sorted anew in every frame, what is no longer wanted
//! leaves it before a worker has it (spec `ui/canvas` 3.4).

use std::collections::HashSet;

use super::key::TileKey;

/// Why an image is wanted; the lower, the sooner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// The smallest level of a page that is visible and has no image yet.
    MissingBase,
    /// The level a visible page needs.
    Needed,
    /// The smallest level of the next and the previous sheet.
    Neighbour,
    /// A small level for the page panel.
    Panel,
}

/// An image the interface would like to have.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    /// The image.
    pub key: TileKey,
    /// Why.
    pub class: Class,
    /// Distance of the image from the centre of the canvas in logical pixels; the nearer
    /// goes first within a class.
    pub distance: f64,
}

/// What waits and what is being rendered.
#[derive(Debug, Default)]
pub struct Queue {
    pending: Vec<Want>,
    running: HashSet<TileKey>,
}

impl Queue {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces what waits by `wants`: images that are no longer wanted leave, new ones join,
    /// and all are sorted by class, then distance, then key (so the order is the same every
    /// time). Images that are being rendered do not wait again.
    pub fn set_wanted(&mut self, wants: impl IntoIterator<Item = Want>) {
        let mut seen = HashSet::new();
        self.pending = wants
            .into_iter()
            .filter(|w| !self.running.contains(&w.key) && seen.insert(w.key.clone()))
            .collect();
        self.pending.sort_by(|a, b| {
            a.class
                .cmp(&b.class)
                .then(a.distance.total_cmp(&b.distance))
                .then_with(|| a.key.cmp(&b.key))
        });
    }

    /// Takes the first image that waits and counts it as being rendered.
    pub fn take(&mut self) -> Option<Want> {
        if self.pending.is_empty() {
            return None;
        }
        let want = self.pending.remove(0);
        self.running.insert(want.key.clone());
        Some(want)
    }

    /// The worker is done with `key`, whatever came of it.
    pub fn finished(&mut self, key: &TileKey) {
        self.running.remove(key);
    }

    /// Whether `key` waits or is being rendered.
    #[must_use]
    pub fn has(&self, key: &TileKey) -> bool {
        self.running.contains(key) || self.pending.iter().any(|w| &w.key == key)
    }

    /// Number of images that wait.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.pending.len()
    }

    /// Number of images that are being rendered.
    #[must_use]
    pub fn running(&self) -> usize {
        self.running.len()
    }

    /// Forgets everything that waits (the images being rendered still finish).
    pub fn clear_waiting(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::super::key::Sha;
    use super::*;

    fn want(page: u32, class: Class, distance: f64) -> Want {
        Want {
            key: TileKey::new(Sha::new(&"ab".repeat(32)).expect("sha"), page, 1, 0, 0),
            class,
            distance,
        }
    }

    fn pages(queue: &mut Queue) -> Vec<u32> {
        std::iter::from_fn(|| queue.take())
            .map(|w| w.key.page)
            .collect()
    }

    #[test]
    fn the_order_is_class_then_distance_then_key() {
        let mut queue = Queue::new();
        queue.set_wanted([
            want(5, Class::Panel, 0.0),
            want(4, Class::Needed, 90.0),
            want(3, Class::Needed, 10.0),
            want(2, Class::MissingBase, 500.0),
            want(1, Class::Neighbour, 0.0),
            want(0, Class::Needed, 10.0),
        ]);
        // Two equal distances are told apart by the key, so the result never flickers.
        assert_eq!(pages(&mut queue), [2, 0, 3, 4, 1, 5]);
    }

    #[test]
    fn a_new_order_drops_what_is_no_longer_wanted() {
        let mut queue = Queue::new();
        queue.set_wanted([want(1, Class::Needed, 0.0), want(2, Class::Needed, 1.0)]);
        let first = queue.take().expect("first");
        assert_eq!(first.key.page, 1);
        // The view moved: page 2 is not visible any more, page 3 is. Page 1 is being
        // rendered and does not wait a second time.
        queue.set_wanted([
            want(1, Class::Needed, 0.0),
            want(3, Class::Needed, 5.0),
            want(3, Class::Neighbour, 5.0),
        ]);
        assert_eq!(queue.waiting(), 1);
        assert!(queue.has(&first.key) && queue.running() == 1);
        assert_eq!(pages(&mut queue), [3]);
        queue.finished(&first.key);
        assert!(!queue.has(&first.key));
        // Once it is done it may be asked for again.
        queue.set_wanted([want(1, Class::Needed, 0.0)]);
        assert_eq!(queue.waiting(), 1);
    }

    #[test]
    fn clearing_keeps_what_runs() {
        let mut queue = Queue::new();
        queue.set_wanted([want(1, Class::Needed, 0.0), want(2, Class::Needed, 1.0)]);
        queue.take().expect("first");
        queue.clear_waiting();
        assert_eq!((queue.waiting(), queue.running()), (0, 1));
        assert!(queue.take().is_none());
    }
}
