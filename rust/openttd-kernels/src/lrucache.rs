/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Size limited cache map with a least recently used eviction strategy (`misc/lrucache.hpp`).

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

/// The link of an item that has no neighbour.
const NONE: usize = usize::MAX;

/// An item, linked to the ones used just after and just before it.
#[derive(Debug)]
struct Item<K, V> {
    key: K,
    data: V,
    newer: usize,
    older: usize,
}

/// `LRUCache`: size limited cache with a least recently used eviction strategy.
#[derive(Debug)]
pub(crate) struct LRUCache<K, V> {
    /// All items, each in its place until the cache is cleared.
    data: Vec<Item<K, V>>,
    /// Map of keys to items.
    lookup: HashMap<K, usize>,
    /// The item used last.
    newest: usize,
    /// The item used longest ago.
    oldest: usize,
    /// Number of items to cache.
    capacity: usize,
}

impl<K: Clone + Eq + Hash, V> LRUCache<K, V> {
    /// Construct new LRU cache map that stores `max_items` items at most.
    pub(crate) fn new(max_items: usize) -> Self {
        Self {
            data: Vec::new(),
            lookup: HashMap::new(),
            newest: NONE,
            oldest: NONE,
            capacity: max_items,
        }
    }

    /// Take an item out of the order of use.
    fn unlink(&mut self, index: usize) {
        let Item { newer, older, .. } = self.data[index];
        match newer {
            NONE => self.newest = older,
            _ => self.data[newer].older = older,
        }
        match older {
            NONE => self.oldest = newer,
            _ => self.data[older].newer = newer,
        }
    }

    /// Make an item that is not in the order of use the one used last.
    fn link(&mut self, index: usize) {
        self.data[index].newer = NONE;
        self.data[index].older = self.newest;
        match self.newest {
            NONE => self.oldest = index,
            newest => self.data[newest].newer = index,
        }
        self.newest = index;
    }

    /// Make an item the one used last.
    fn renew(&mut self, index: usize) {
        if index != self.newest {
            self.unlink(index);
            self.link(index);
        }
    }

    /// `GetIfValid(key)`, after `Insert` of the key and the item that `make` returns if the cache
    /// has none for `key`: get an item from the cache, and make it the one used last. `Insert`
    /// deletes the least used item if maximum items are cached.
    pub(crate) fn get_or_insert_with<Q: Hash + Eq + ?Sized>(
        &mut self,
        key: &Q,
        make: impl FnOnce() -> (K, V),
    ) -> &mut V
    where
        K: Borrow<Q>,
    {
        let index = if let Some(&index) = self.lookup.get(key) {
            self.renew(index);
            index
        } else {
            let (key, data) = make();
            let item = Item {
                key: key.clone(),
                data,
                newer: NONE,
                older: NONE,
            };
            let index = if self.data.len() >= self.capacity {
                let index = self.oldest;
                self.unlink(index);
                self.lookup.remove(self.data[index].key.borrow());
                self.data[index] = item;
                index
            } else {
                self.data.push(item);
                self.data.len() - 1
            };
            self.link(index);
            self.lookup.insert(key, index);
            index
        };
        &mut self.data[index].data
    }

    /// `Contains`: test if a key is already contained in the cache.
    #[cfg(any(
        test,
        all(
            not(openttd_dedicated),
            any(
                all(feature = "sdl2", feature = "opengl"),
                all(windows, any(feature = "opengl", test))
            )
        )
    ))]
    pub(crate) fn contains(&self, key: &K) -> bool {
        self.lookup.contains_key(key)
    }

    /// `Insert`: insert a new data item with a specified key, or replace the item that the key
    /// has, which stays where it is in the order of use.
    #[cfg(any(
        test,
        all(
            not(openttd_dedicated),
            any(
                all(feature = "sdl2", feature = "opengl"),
                all(windows, any(feature = "opengl", test))
            )
        )
    ))]
    pub(crate) fn insert(&mut self, key: K, item: V) {
        if let Some(&index) = self.lookup.get(&key) {
            /* Replace old value. */
            self.data[index].data = item;
        } else {
            /* Delete least used item if maximum items cached, and insert new item. */
            self.get_or_insert_with(&key.clone(), || (key, item));
        }
    }

    /// `Get`: get an item from the cache, and make it the one used last. The original throws if
    /// it has none; its callers ask first.
    #[cfg(any(
        test,
        all(
            not(openttd_dedicated),
            any(
                all(feature = "sdl2", feature = "opengl"),
                all(windows, any(feature = "opengl", test))
            )
        )
    ))]
    pub(crate) fn get(&mut self, key: &K) -> Option<&mut V> {
        let index = *self.lookup.get(key)?;
        /* Move to front if needed. */
        self.renew(index);
        Some(&mut self.data[index].data)
    }

    /// The number of items.
    #[cfg(all(test, windows))]
    pub(crate) const fn len(&self) -> usize {
        self.data.len()
    }

    /// Clear the cache.
    pub(crate) fn clear(&mut self) {
        self.lookup.clear();
        self.data.clear();
        self.newest = NONE;
        self.oldest = NONE;
    }
}

#[cfg(test)]
mod tests {
    use super::LRUCache;

    #[test]
    fn the_item_used_longest_ago_goes_first_and_a_hit_renews_one() {
        let mut cache = LRUCache::new(3);
        // Use the key, and return whether the cache had it.
        let mut hits = |keys: &[u32]| {
            let mut hit = |key: &u32| {
                let mut has_key = true;
                let data = *cache.get_or_insert_with(key, || {
                    has_key = false;
                    (*key, key * 10)
                });
                assert_eq!(data, key * 10);
                has_key
            };
            keys.iter().map(&mut hit).collect::<Vec<_>>()
        };
        assert_eq!(hits(&[1, 2, 3]), [false; 3]);
        // 1 is renewed from the end and 3 from the middle of the order, so 4 takes 2's place.
        assert_eq!(hits(&[1, 3, 4]), [true, true, false]);
        assert_eq!(hits(&[1, 3, 4]), [true; 3]);
        assert_eq!(hits(&[2, 3, 4, 2]), [false, true, true, true]);
        assert_eq!(hits(&[1]), [false]);

        cache.clear();
        assert!(cache.lookup.is_empty());
    }

    #[test]
    fn a_get_renews_an_item_and_asking_or_replacing_does_not() {
        let mut cache = LRUCache::new(2);
        cache.insert(1, 'a');
        cache.insert(2, 'b');
        assert!(cache.contains(&1));
        cache.insert(1, 'A');
        // 1 is still the older one.
        cache.insert(3, 'c');
        assert_eq!(cache.get(&1), None);
        assert_eq!(cache.get(&2), Some(&mut 'b'));
        // Now 3 is.
        cache.insert(4, 'd');
        assert!(!cache.contains(&3));
        assert_eq!(cache.get(&2), Some(&mut 'b'));
        cache.insert(2, 'B');
        assert_eq!(cache.get(&2), Some(&mut 'B'));
    }
}
