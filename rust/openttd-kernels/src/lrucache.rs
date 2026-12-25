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
            if index != self.newest {
                self.unlink(index);
                self.link(index);
            }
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

    /// Clear the cache.
    pub(crate) fn clear(&mut self) {
        self.lookup.clear();
        self.data.clear();
        self.newest = NONE;
        self.oldest = NONE;
    }
}
