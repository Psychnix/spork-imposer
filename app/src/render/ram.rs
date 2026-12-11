// SPDX-License-Identifier: GPL-3.0-or-later

//! The memory cache of the tile service: least recently used, limited in bytes, never
//! dropping what is on the screen (spec `ui/canvas` 3.3).

use std::collections::{BTreeMap, HashMap, HashSet};

use super::key::TileKey;

/// Entries by key, with the order of their last use.
#[derive(Debug)]
pub struct RamCache<V> {
    entries: HashMap<TileKey, Entry<V>>,
    order: BTreeMap<u64, TileKey>,
    clock: u64,
    bytes: usize,
    limit: usize,
}

#[derive(Debug)]
struct Entry<V> {
    value: V,
    bytes: usize,
    used: u64,
}

impl<V> RamCache<V> {
    /// An empty cache that keeps about `limit` bytes.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            clock: 0,
            bytes: 0,
            limit,
        }
    }

    /// Changes the limit; takes effect with the next [`RamCache::evict`].
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }

    /// Bytes held.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The limit in bytes.
    #[must_use]
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Bytes of the entry `key`, if it is held.
    #[must_use]
    pub fn bytes_of(&self, key: &TileKey) -> Option<usize> {
        self.entries.get(key).map(|e| e.bytes)
    }

    /// Number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The pages of the keys held, for tests.
    #[cfg(test)]
    pub(crate) fn entries_pages(&self) -> Vec<u32> {
        self.entries.keys().map(|k| k.page).collect()
    }

    /// Whether the cache is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `key` is held; does not count as a use.
    #[must_use]
    pub fn contains(&self, key: &TileKey) -> bool {
        self.entries.contains_key(key)
    }

    /// The value of `key`, which counts as a use.
    pub fn get(&mut self, key: &TileKey) -> Option<&V> {
        self.touch(key);
        self.entries.get(key).map(|e| &e.value)
    }

    /// The value of `key` without counting a use.
    #[must_use]
    pub fn peek(&self, key: &TileKey) -> Option<&V> {
        self.entries.get(key).map(|e| &e.value)
    }

    /// Stores a value of `bytes` bytes, replacing an older one of the same key.
    pub fn insert(&mut self, key: TileKey, value: V, bytes: usize) {
        self.remove(&key);
        self.clock += 1;
        self.order.insert(self.clock, key.clone());
        self.bytes += bytes;
        self.entries.insert(
            key,
            Entry {
                value,
                bytes,
                used: self.clock,
            },
        );
    }

    /// Removes `key`.
    pub fn remove(&mut self, key: &TileKey) -> Option<V> {
        let entry = self.entries.remove(key)?;
        self.order.remove(&entry.used);
        self.bytes -= entry.bytes;
        Some(entry.value)
    }

    /// Removes everything.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }

    /// Drops the least recently used entries until the limit holds; the keys in `keep` stay
    /// even when that leaves the cache over the limit. Returns the dropped keys.
    pub fn evict(&mut self, keep: &HashSet<TileKey>) -> Vec<TileKey> {
        let mut dropped = Vec::new();
        if self.bytes <= self.limit {
            return dropped;
        }
        let candidates: Vec<TileKey> = self.order.values().cloned().collect();
        for key in candidates {
            if self.bytes <= self.limit {
                break;
            }
            if keep.contains(&key) {
                continue;
            }
            self.remove(&key);
            dropped.push(key);
        }
        dropped
    }

    fn touch(&mut self, key: &TileKey) {
        let Some(entry) = self.entries.get_mut(key) else {
            return;
        };
        self.order.remove(&entry.used);
        self.clock += 1;
        entry.used = self.clock;
        self.order.insert(self.clock, key.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::super::key::Sha;
    use super::*;

    fn key(page: u32) -> TileKey {
        TileKey::new(Sha::new(&"ab".repeat(32)).expect("sha"), page, 1, 0, 0)
    }

    #[test]
    fn the_least_recently_used_goes_first() {
        let mut cache = RamCache::new(300);
        for page in 0..3 {
            cache.insert(key(page), page, 100);
        }
        assert_eq!(cache.bytes(), 300);
        // Page 0 is used again, so page 1 is the oldest.
        assert_eq!(cache.get(&key(0)), Some(&0));
        cache.insert(key(3), 3, 100);
        let dropped = cache.evict(&HashSet::new());
        assert_eq!(dropped, [key(1)]);
        assert!(cache.contains(&key(0)) && cache.contains(&key(2)) && cache.contains(&key(3)));
        assert_eq!(cache.bytes(), 300);
        // Looking without using does not protect an entry.
        assert_eq!(cache.peek(&key(2)), Some(&2));
        cache.insert(key(4), 4, 100);
        assert_eq!(cache.evict(&HashSet::new()), [key(2)]);
    }

    #[test]
    fn what_is_on_the_screen_is_never_dropped() {
        let mut cache = RamCache::new(100);
        for page in 0..4 {
            cache.insert(key(page), page, 100);
        }
        let keep: HashSet<TileKey> = [key(0), key(1)].into();
        let dropped = cache.evict(&keep);
        // The two others go, and the cache stays over its limit because the rest is visible.
        assert_eq!(dropped, [key(2), key(3)]);
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.bytes(), 200);
        // Once nothing is kept any more, the limit holds again.
        assert_eq!(cache.evict(&HashSet::new()), [key(0)]);
        assert_eq!(cache.bytes(), 100);
    }

    #[test]
    fn replacing_and_removing_keep_the_byte_count() {
        let mut cache = RamCache::new(1000);
        cache.insert(key(0), "a", 100);
        cache.insert(key(0), "b", 40);
        assert_eq!((cache.len(), cache.bytes()), (1, 40));
        assert_eq!(cache.remove(&key(0)), Some("b"));
        assert!(cache.is_empty() && cache.bytes() == 0);
        cache.insert(key(1), "c", 5);
        cache.clear();
        assert!(cache.is_empty() && cache.bytes() == 0);
        assert!(cache.remove(&key(1)).is_none());
    }
}
