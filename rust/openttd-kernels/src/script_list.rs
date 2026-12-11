/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `ScriptList` (`script_list.cpp`): the list's items, its sorter and its modification
//! counter. The bodies that call the Squirrel VM are in [`control`].
//!
//! The sorter keeps no iterator. In the original its `value_iter`/`item_iter` always
//! designates the node of `item_next`, or `end()` when `item_next` is empty, because
//! `RemoveItem` and `SetValue` call `sorter->Remove(item)` before they touch a node; so the
//! successor of the iterator is the successor of `item_next` by key, which `find_next`
//! looks up. `RetargetIterator` therefore has no body here.
//!
//! The exports are the native `ScriptList` facade's shims. Each receives `list`, the Rust
//! owner of the calling `ScriptList` from [`openttd_rust_list_new`] and not yet destroyed,
//! with no other reference to it live for the call; a second list argument is another
//! such owner, which the export has compared with the first before forming any reference.

#[path = "script_list_control.rs"]
pub(crate) mod control;

use crate::debug::debug;
use crate::services_assert;
use crate::squirrel::{SQInteger, SQObjectType};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::ptr;

/// `MAX_VALUATE_OPS`: the number of ops a valuate or list filter function may consume.
pub(crate) const MAX_VALUATE_OPS: SQInteger = 1_000_000;

/// `ScriptList::SorterType`: type of sorter, over the unscoped enum's `int`. The field is
/// crate-visible only.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SorterType(pub(crate) i32);
crate::enum_type::impl_underlying!(SorterType, i32);
impl SorterType {
    /// Sort the list based on the value of the item.
    pub const SORT_BY_VALUE: Self = Self(0);
    /// Sort the list based on the item itself.
    pub const SORT_BY_ITEM: Self = Self(1);
}

/// `ScriptList::ScriptListMap`: list per item.
type ScriptListMap = BTreeMap<SQInteger, SQInteger>;

/// A node of [`ScriptListSet`]: one `(value, item)` pair.
#[derive(Clone)]
struct Node {
    key: (SQInteger, SQInteger),
    /// The height of the node's subtree.
    height: u8,
    left: usize,
    right: usize,
}

/// No node: an empty subtree.
const NIL: usize = usize::MAX;

/// `ScriptList::ScriptListSet`: list per value, the original's `std::set` of
/// `(value, item)` pairs, as an AVL tree over a vector of nodes. `SetValue` moves an
/// item's node to its new value without allocating, as the original's
/// `extract`/`insert` of the same node does (a `BTreeSet` may allocate on that
/// reinsertion). An erased node's slot takes the last node, so the vector holds only live
/// nodes and a copy copies only them; `clear` releases it, as the original frees its
/// nodes. The tree's height stays below 1.45 log2 of the node count, which bounds the
/// recursion of every operation whatever keys a script chooses.
#[derive(Clone)]
struct ScriptListSet {
    nodes: Vec<Node>,
    root: usize,
}

impl ScriptListSet {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            root: NIL,
        }
    }

    fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn clear(&mut self) {
        self.nodes = Vec::new();
        self.root = NIL;
    }

    /// The smallest pair.
    fn first(&self) -> Option<(SQInteger, SQInteger)> {
        let mut t = self.root;
        let mut found = None;
        while t != NIL {
            found = Some(self.nodes[t].key);
            t = self.nodes[t].left;
        }
        found
    }

    /// The largest pair.
    fn last(&self) -> Option<(SQInteger, SQInteger)> {
        let mut t = self.root;
        let mut found = None;
        while t != NIL {
            found = Some(self.nodes[t].key);
            t = self.nodes[t].right;
        }
        found
    }

    /// The smallest pair above `key`: `++iter`.
    fn after(&self, key: (SQInteger, SQInteger)) -> Option<(SQInteger, SQInteger)> {
        let mut t = self.root;
        let mut found = None;
        while t != NIL {
            if self.nodes[t].key > key {
                found = Some(self.nodes[t].key);
                t = self.nodes[t].left;
            } else {
                t = self.nodes[t].right;
            }
        }
        found
    }

    /// The largest pair below `key`: `--iter`.
    fn before(&self, key: (SQInteger, SQInteger)) -> Option<(SQInteger, SQInteger)> {
        let mut t = self.root;
        let mut found = None;
        while t != NIL {
            if self.nodes[t].key < key {
                found = Some(self.nodes[t].key);
                t = self.nodes[t].right;
            } else {
                t = self.nodes[t].left;
            }
        }
        found
    }

    fn contains(&self, key: (SQInteger, SQInteger)) -> bool {
        let mut t = self.root;
        while t != NIL {
            match key.cmp(&self.nodes[t].key) {
                Ordering::Less => t = self.nodes[t].left,
                Ordering::Greater => t = self.nodes[t].right,
                Ordering::Equal => return true,
            }
        }
        false
    }

    fn height(&self, t: usize) -> u8 {
        if t == NIL { 0 } else { self.nodes[t].height }
    }

    /// Recompute the height of `t` from its children.
    fn update(&mut self, t: usize) {
        let height = self
            .height(self.nodes[t].left)
            .max(self.height(self.nodes[t].right));
        self.nodes[t].height = height + 1;
    }

    fn rotate_right(&mut self, t: usize) -> usize {
        let left = self.nodes[t].left;
        self.nodes[t].left = self.nodes[left].right;
        self.nodes[left].right = t;
        self.update(t);
        self.update(left);
        left
    }

    fn rotate_left(&mut self, t: usize) -> usize {
        let right = self.nodes[t].right;
        self.nodes[t].right = self.nodes[right].left;
        self.nodes[right].left = t;
        self.update(t);
        self.update(right);
        right
    }

    /// Restore the AVL balance of `t`, whose children differ in height by at most two.
    fn balance(&mut self, t: usize) -> usize {
        self.update(t);
        let (left, right) = (self.nodes[t].left, self.nodes[t].right);
        if self.height(left) > self.height(right) + 1 {
            if self.height(self.nodes[left].right) > self.height(self.nodes[left].left) {
                self.nodes[t].left = self.rotate_left(left);
            }
            return self.rotate_right(t);
        }
        if self.height(right) > self.height(left) + 1 {
            if self.height(self.nodes[right].left) > self.height(self.nodes[right].right) {
                self.nodes[t].right = self.rotate_right(right);
            }
            return self.rotate_left(t);
        }
        t
    }

    /// Link the unlinked node `node` into the subtree `t`; returns the new subtree.
    fn link(&mut self, t: usize, node: usize) -> usize {
        if t == NIL {
            return node;
        }
        if self.nodes[node].key < self.nodes[t].key {
            let left = self.link(self.nodes[t].left, node);
            self.nodes[t].left = left;
        } else {
            let right = self.link(self.nodes[t].right, node);
            self.nodes[t].right = right;
        }
        self.balance(t)
    }

    /// Unlink the smallest node of the non-empty subtree `t`; returns the new subtree and
    /// the node.
    fn unlink_first(&mut self, t: usize) -> (usize, usize) {
        let left = self.nodes[t].left;
        if left == NIL {
            return (self.nodes[t].right, t);
        }
        let (left, first) = self.unlink_first(left);
        self.nodes[t].left = left;
        (self.balance(t), first)
    }

    /// Unlink the node of `key` from the subtree `t`; returns the new subtree and the node.
    fn unlink(&mut self, t: usize, key: (SQInteger, SQInteger)) -> (usize, Option<usize>) {
        if t == NIL {
            return (NIL, None);
        }
        let node = match key.cmp(&self.nodes[t].key) {
            Ordering::Less => {
                let (left, node) = self.unlink(self.nodes[t].left, key);
                self.nodes[t].left = left;
                node
            }
            Ordering::Greater => {
                let (right, node) = self.unlink(self.nodes[t].right, key);
                self.nodes[t].right = right;
                node
            }
            Ordering::Equal => {
                let (left, right) = (self.nodes[t].left, self.nodes[t].right);
                if right == NIL {
                    return (left, Some(t));
                }
                let (right, next) = self.unlink_first(right);
                self.nodes[next].left = left;
                self.nodes[next].right = right;
                return (self.balance(next), Some(t));
            }
        };
        (self.balance(t), node)
    }

    /// Reset the unlinked node `node` to a leaf and link it in at its key.
    fn relink(&mut self, node: usize) {
        self.nodes[node].left = NIL;
        self.nodes[node].right = NIL;
        self.nodes[node].height = 1;
        self.root = self.link(self.root, node);
    }

    /// `insert`/`emplace` of a pair not in the set.
    fn insert(&mut self, key: (SQInteger, SQInteger)) {
        self.nodes.push(Node {
            key,
            height: 1,
            left: NIL,
            right: NIL,
        });
        self.relink(self.nodes.len() - 1);
    }

    /// `erase` of the pair `key`, which is in the set.
    fn remove(&mut self, key: (SQInteger, SQInteger)) {
        let (root, node) = self.unlink(self.root, key);
        self.root = root;
        let Some(node) = node else {
            return;
        };
        // The last node moves into the erased node's slot: repoint its parent's link.
        let last = self.nodes.len() - 1;
        if node != last {
            let moved = self.nodes[last].key;
            let (mut parent, mut t) = (NIL, self.root);
            while t != last {
                parent = t;
                t = if moved < self.nodes[t].key {
                    self.nodes[t].left
                } else {
                    self.nodes[t].right
                };
            }
            if parent == NIL {
                self.root = node;
            } else if self.nodes[parent].left == last {
                self.nodes[parent].left = node;
            } else {
                self.nodes[parent].right = node;
            }
        }
        self.nodes.swap_remove(node);
    }

    /// `extract` of the node of `key`, which is in the set, a change of its value to
    /// `value` and its `insert`: the node moves without an allocation.
    fn set_value(&mut self, key: (SQInteger, SQInteger), value: SQInteger) {
        let (root, node) = self.unlink(self.root, key);
        self.root = root;
        if let Some(node) = node {
            self.nodes[node].key.0 = value;
            self.relink(node);
        }
    }
}

/// `ScriptListSorter`: the iteration state of the list's sorting algorithm. Its class in
/// the original is the list's `sorter_type` and `sort_ascending`.
struct ScriptListSorter {
    /// Whether we have more items to iterate over.
    has_no_more_items: bool,
    /// The next item we will show, or `None` if there are no more items to iterate over.
    item_next: Option<SQInteger>,
}

/// What a sorter reads of its list: the original's `list` pointer and the sorter's class.
#[derive(Clone, Copy)]
struct Sorted<'a> {
    items: &'a ScriptListMap,
    values: &'a ScriptListSet,
    sorter_type: SorterType,
    sort_ascending: bool,
}

impl Default for ScriptListSorter {
    /// `ScriptListSorter::ScriptListSorter`.
    fn default() -> Self {
        Self {
            has_no_more_items: true,
            item_next: None,
        }
    }
}

impl ScriptListSorter {
    /// `ScriptListSorter*::Begin`: get the first item of the sorter.
    fn begin(&mut self, list: Sorted<'_>) -> Option<SQInteger> {
        let first = match (list.sorter_type, list.sort_ascending) {
            (SorterType::SORT_BY_VALUE, true) => {
                if list.values.is_empty() {
                    self.item_next = None;
                    return None;
                }
                list.values.first().map(|(_, item)| item)
            }
            (SorterType::SORT_BY_VALUE, false) => {
                if list.values.is_empty() {
                    self.item_next = None;
                    return None;
                }
                list.values.last().map(|(_, item)| item)
            }
            (_, true) => {
                if list.items.is_empty() {
                    self.item_next = None;
                    return None;
                }
                list.items.first_key_value().map(|(&item, _)| item)
            }
            (_, false) => {
                if list.items.is_empty() {
                    self.item_next = None;
                    return None;
                }
                list.items.last_key_value().map(|(&item, _)| item)
            }
        };
        self.has_no_more_items = false;

        self.item_next = first;

        let item_current = self.item_next;
        self.find_next(list);
        item_current
    }

    /// `ScriptListSorter*::FindNext`: actually try to find the next item.
    fn find_next(&mut self, list: Sorted<'_>) {
        // The iterator is `end()` exactly when `item_next` is empty.
        let Some(item) = self.item_next.take() else {
            self.has_no_more_items = true;
            return;
        };
        self.item_next = match (list.sorter_type, list.sort_ascending) {
            (SorterType::SORT_BY_VALUE, true) => {
                let value = (list.items[&item], item);
                list.values.after(value).map(|(_, item)| item)
            }
            (SorterType::SORT_BY_VALUE, false) => {
                // Use 'end' as marker for 'beyond begin'.
                let value = (list.items[&item], item);
                list.values.before(value).map(|(_, item)| item)
            }
            (_, true) => list
                .items
                .range((Excluded(item), Unbounded))
                .next()
                .map(|(&item, _)| item),
            (_, false) => {
                // Use 'end' as marker for 'beyond begin'.
                list.items
                    .range((Unbounded, Excluded(item)))
                    .next_back()
                    .map(|(&item, _)| item)
            }
        };
    }

    /// `ScriptListSorter::End`: stop iterating a sorter.
    fn end(&mut self) {
        self.item_next = None;
        self.has_no_more_items = true;
    }

    /// `ScriptListSorter::Next`: get the next item of the sorter.
    fn next(&mut self, list: Sorted<'_>) -> Option<SQInteger> {
        if self.is_end(list) {
            return None;
        }

        let item_current = self.item_next;
        self.find_next(list);
        item_current
    }

    /// `ScriptListSorter::IsEnd`: see if the sorter has reached the end.
    fn is_end(&self, list: Sorted<'_>) -> bool {
        list.items.is_empty() || self.has_no_more_items
    }

    /// `ScriptListSorter::Remove`: callback from the list if an item gets removed.
    fn remove(&mut self, list: Sorted<'_>, item: SQInteger) {
        if self.is_end(list) {
            return;
        }

        // If we remove the 'next' item, skip to the next.
        if Some(item) == self.item_next {
            self.find_next(list);
        }
    }
}

/// `ScriptList`'s members.
pub(crate) struct List {
    /// Sorting algorithm.
    sorter: ScriptListSorter,
    /// Sorting type.
    sorter_type: SorterType,
    /// Whether to sort ascending or descending.
    sort_ascending: bool,
    /// Whether an iteration has been started.
    initialized: bool,
    /// Number of modification that has been done. To prevent changing data while
    /// valuating. Each `modifications++` wraps, as the compiled original's `int` does;
    /// the count is only compared for equality.
    modifications: i32,
    /// The items in the list.
    items: ScriptListMap,
    /// The items in the list, sorted by value.
    values: ScriptListSet,
}

impl Default for List {
    /// `ScriptList::ScriptList`.
    fn default() -> Self {
        Self {
            // Default sorter.
            sorter: ScriptListSorter::default(),
            sorter_type: SorterType::SORT_BY_VALUE,
            sort_ascending: false,
            initialized: false,
            modifications: 0,
            items: ScriptListMap::new(),
            values: ScriptListSet::new(),
        }
    }
}

impl List {
    /// The sorter and what it reads of this list.
    fn sorter(&mut self) -> (&mut ScriptListSorter, Sorted<'_>) {
        (
            &mut self.sorter,
            Sorted {
                items: &self.items,
                values: &self.values,
                sorter_type: self.sorter_type,
                sort_ascending: self.sort_ascending,
            },
        )
    }

    /// `std::next(iter)` of the item iterator at `item`.
    fn next_item(&self, item: SQInteger) -> Option<(SQInteger, SQInteger)> {
        self.items
            .range((Excluded(item), Unbounded))
            .next()
            .map(|(&item, &value)| (item, value))
    }

    /// `ScriptList::HasItem`: check if an item is in the list.
    pub(crate) fn has_item(&self, item: SQInteger) -> bool {
        self.items.contains_key(&item)
    }

    /// `ScriptList::Clear`: clear the list, making `Count()` returning 0 and
    /// `IsEmpty()` returning true.
    fn clear(&mut self) {
        self.modifications = self.modifications.wrapping_add(1);

        self.items.clear();
        self.values.clear();
        self.sorter.end();
    }

    /// `ScriptList::AddItem`: add a single item to the list.
    pub(crate) fn add_item(&mut self, item: SQInteger, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        if self.has_item(item) {
            return;
        }

        self.items.insert(item, value);
        self.values.insert((value, item));
    }

    /// `ScriptList::RemoveItem`: remove a single item from the list.
    pub(crate) fn remove_item(&mut self, item: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let Some(&value) = self.items.get(&item) else {
            return;
        };

        let (sorter, list) = self.sorter();
        sorter.remove(list, item);
        let found = self.values.contains((value, item));
        services_assert::native_check(found);
        self.values.remove((value, item));
        self.items.remove(&item);
    }

    /// `ScriptList::Begin`: go to the beginning of the list and return the item.
    fn begin(&mut self) -> SQInteger {
        self.initialized = true;
        let (sorter, list) = self.sorter();
        sorter.begin(list).unwrap_or(0)
    }

    /// `ScriptList::Next`: go to the next item in the list and return the item.
    fn next(&mut self) -> SQInteger {
        if !self.initialized {
            debug!(script, 0, "Next() is invalid as Begin() is never called");
            return 0;
        }
        let (sorter, list) = self.sorter();
        sorter.next(list).unwrap_or(0)
    }

    /// `ScriptList::IsEmpty`: check if a list is empty.
    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// `ScriptList::IsEnd`: check if there is an element left.
    fn is_end(&mut self) -> bool {
        if !self.initialized {
            debug!(script, 0, "IsEnd() is invalid as Begin() is never called");
            return true;
        }
        let (sorter, list) = self.sorter();
        sorter.is_end(list)
    }

    /// `ScriptList::Count`: returns the amount of items in the list.
    #[allow(
        clippy::cast_possible_wrap,
        reason = "ScriptList::Count's size_t to SQInteger conversion; allocated nodes keep it below i64::MAX"
    )]
    fn count(&self) -> SQInteger {
        self.items.len() as SQInteger
    }

    /// `ScriptList::GetValue`: get the value that belongs to this item.
    pub(crate) fn get_value(&self, item: SQInteger) -> SQInteger {
        self.items.get(&item).copied().unwrap_or(0)
    }

    /// `ScriptList::SetValue`: set a value of an item directly.
    pub(crate) fn set_value(&mut self, item: SQInteger, value: SQInteger) -> bool {
        self.modifications = self.modifications.wrapping_add(1);

        let Some(&value_old) = self.items.get(&item) else {
            return false;
        };

        if value_old == value {
            return true;
        }

        // This skips the pending item even when sorting by item, as the original does.
        let (sorter, list) = self.sorter();
        sorter.remove(list, item);
        let found = self.values.contains((value_old, item));
        services_assert::native_check(found);
        self.items.insert(item, value);
        self.values.set_value((value_old, item), value);

        true
    }

    /// `ScriptList::Sort`: sort this list by the given sorter and direction.
    fn sort(&mut self, sorter: SorterType, ascending: bool) {
        self.modifications = self.modifications.wrapping_add(1);

        if sorter != SorterType::SORT_BY_VALUE && sorter != SorterType::SORT_BY_ITEM {
            return;
        }
        if sorter == self.sorter_type && ascending == self.sort_ascending {
            return;
        }

        // Each of the original's four sorter classes starts in the same state.
        match sorter {
            SorterType::SORT_BY_ITEM | SorterType::SORT_BY_VALUE => {
                self.sorter = ScriptListSorter::default();
            }
            _ => services_assert::not_reached(),
        }
        self.sorter_type = sorter;
        self.sort_ascending = ascending;
        self.initialized = false;
    }

    /// `ScriptList::AddList`: add one list to another one. `None` is this list itself.
    fn add_list(&mut self, list: Option<&Self>) {
        let Some(list) = list else {
            return;
        };

        if self.is_empty() {
            // If this is empty, we can just take the items of the other list as is.
            self.items.clone_from(&list.items);
            self.values.clone_from(&list.values);
            self.modifications = self.modifications.wrapping_add(1);
        } else {
            for (&item, &value) in &list.items {
                self.add_item(item, 0);
                self.set_value(item, value);
            }
        }
    }

    /// `ScriptList::SwapList`: swap the contents of two lists. `None` is this list itself.
    fn swap_list(&mut self, list: Option<&mut Self>) {
        let Some(list) = list else {
            return;
        };

        std::mem::swap(&mut self.items, &mut list.items);
        std::mem::swap(&mut self.values, &mut list.values);
        std::mem::swap(&mut self.sorter, &mut list.sorter);
        std::mem::swap(&mut self.sorter_type, &mut list.sorter_type);
        std::mem::swap(&mut self.sort_ascending, &mut list.sort_ascending);
        std::mem::swap(&mut self.initialized, &mut list.initialized);
        std::mem::swap(&mut self.modifications, &mut list.modifications);
        // `sorter->Retarget(this)` and `list->sorter->Retarget(list)`: the sorters keep no
        // iterator (see the module comment), so nothing is left to retarget.
    }

    /// `ScriptList::RemoveAboveValue`: removes all items with a higher value than `value`.
    fn remove_above_value(&mut self, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value > value {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::RemoveBelowValue`: removes all items with a lower value than `value`.
    fn remove_below_value(&mut self, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value < value {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::RemoveBetweenValue`: removes all items with a value above `start` and
    /// below `end`.
    fn remove_between_value(&mut self, start: SQInteger, end: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value > start && item_value < end {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::RemoveValue`: remove all items with this value.
    fn remove_value(&mut self, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value == value {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::RemoveTop`: remove the first `count` items.
    fn remove_top(&mut self, mut count: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        if !self.sort_ascending {
            self.sort(self.sorter_type, !self.sort_ascending);
            self.remove_bottom(count);
            self.sort(self.sorter_type, !self.sort_ascending);
            return;
        }

        match self.sorter_type {
            SorterType::SORT_BY_VALUE => {
                while let Some((_, item)) = self.values.first() {
                    // `--count` wraps at SQInteger's minimum, as the compiled original does.
                    count = count.wrapping_sub(1);
                    if count < 0 {
                        return;
                    }
                    self.remove_item(item);
                }
            }
            SorterType::SORT_BY_ITEM => {
                while let Some((&item, _)) = self.items.first_key_value() {
                    // `--count` wraps at SQInteger's minimum, as the compiled original does.
                    count = count.wrapping_sub(1);
                    if count < 0 {
                        return;
                    }
                    self.remove_item(item);
                }
            }
            _ => services_assert::not_reached(),
        }
    }

    /// `ScriptList::RemoveBottom`: remove the last `count` items.
    fn remove_bottom(&mut self, mut count: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        if !self.sort_ascending {
            self.sort(self.sorter_type, !self.sort_ascending);
            self.remove_top(count);
            self.sort(self.sorter_type, !self.sort_ascending);
            return;
        }

        match self.sorter_type {
            SorterType::SORT_BY_VALUE => {
                while let Some((_, item)) = self.values.last() {
                    // `--count` wraps at SQInteger's minimum, as the compiled original does.
                    count = count.wrapping_sub(1);
                    if count < 0 {
                        return;
                    }
                    self.remove_item(item);
                }
            }
            SorterType::SORT_BY_ITEM => {
                while let Some((&item, _)) = self.items.last_key_value() {
                    // `--count` wraps at SQInteger's minimum, as the compiled original does.
                    count = count.wrapping_sub(1);
                    if count < 0 {
                        return;
                    }
                    self.remove_item(item);
                }
            }
            _ => services_assert::not_reached(),
        }
    }

    /// `ScriptList::RemoveList`: remove everything that is in the given list from this
    /// list (same item index that is). `None` is this list itself.
    fn remove_list(&mut self, list: Option<&Self>) {
        self.modifications = self.modifications.wrapping_add(1);

        if let Some(list) = list {
            for &item in list.items.keys() {
                self.remove_item(item);
            }
        } else {
            self.clear();
        }
    }

    /// `ScriptList::KeepAboveValue`: keep all items with a higher value than `value`.
    fn keep_above_value(&mut self, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value <= value {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::KeepBelowValue`: keep all items with a lower value than `value`.
    fn keep_below_value(&mut self, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value >= value {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::KeepBetweenValue`: keep all items with a value above `start` and below
    /// `end`.
    fn keep_between_value(&mut self, start: SQInteger, end: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value <= start || item_value >= end {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::KeepValue`: keep all items with this value.
    fn keep_value(&mut self, value: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        let mut iter = self.items.first_key_value().map(|(&k, &v)| (k, v));
        while let Some((item, item_value)) = iter {
            let next_iter = self.next_item(item);
            if item_value != value {
                self.remove_item(item);
            }
            iter = next_iter;
        }
    }

    /// `ScriptList::KeepTop`: keep the first `count` items, i.e. remove everything except
    /// the first `count` items.
    fn keep_top(&mut self, count: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        // `Count() - count` wraps, as the compiled original does, including at SQInteger's
        // minimum.
        self.remove_bottom(self.count().wrapping_sub(count));
    }

    /// `ScriptList::KeepBottom`: keep the last `count` items, i.e. remove everything except
    /// the last `count` items.
    fn keep_bottom(&mut self, count: SQInteger) {
        self.modifications = self.modifications.wrapping_add(1);

        // `Count() - count` wraps, as the compiled original does, including at SQInteger's
        // minimum.
        self.remove_top(self.count().wrapping_sub(count));
    }

    /// `ScriptList::KeepList`: keep everything that is in the given list from this list
    /// (same item index that is). `None` is this list itself.
    fn keep_list(&mut self, list: Option<&Self>) {
        let Some(list) = list else {
            return;
        };

        self.modifications = self.modifications.wrapping_add(1);

        let mut tmp = Self::default();
        tmp.add_list(Some(self));
        tmp.remove_list(Some(list));
        self.remove_list(Some(&tmp));
    }

    /// `ScriptList::CopyList`: copy the content of a list into this list. `None` is this
    /// list itself, which the assignments leave as it is.
    fn copy_list(&mut self, list: Option<&Self>) {
        let (sorter_type, sort_ascending) = list
            .map_or((self.sorter_type, self.sort_ascending), |list| {
                (list.sorter_type, list.sort_ascending)
            });
        self.sort(sorter_type, sort_ascending);
        if let Some(list) = list {
            self.items.clone_from(&list.items);
            self.values.clone_from(&list.values);
        }
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// A VM operation's input: the result of the action the native driver last performed.
    #[derive(Clone, Copy)]
    "OpenTTDListControlInput" ["script_list"] => pub struct Input {
        /// An integer result: the stack top, `sq_getinteger`'s value or a pool index.
        pub a: i64,
        /// `sq_getbool`'s full-width `SQBool`, or whether `sq_next`, `sq_call` succeeded or
        /// a filtered item follows.
        pub flag: u64,
        /// `sq_gettype`'s result.
        pub kind: SQObjectType,
    }
    /// The VM action a body asks the native driver to perform next.
    "OpenTTDListControlAction" ["script_list"] => pub struct Action {
        /// The action's integer: a stack index, count, value or result.
        pub a: i64,
        /// The action's text (`'static` Rust bytes), or null.
        pub message: *const u8,
        /// The length of `message`.
        pub message_size: usize,
        /// One of the native `OpenTTDListControlActionKind` values.
        pub kind: u32,
    }
    /// A VM operation's resumable state, held zeroed by the native driver.
    "OpenTTDListControl" ["script_list"] => pub struct Control {
        /// The point at which the body resumes.
        pub phase: u8,
        /// Whether `item` holds the current item.
        pub has_item: bool,
        /// `nparam`: the number of parameters given after the instance.
        pub nparam: i32,
        /// `i`: the extra argument being pushed.
        pub i: i32,
        /// The current item, or the index `_set` assigns.
        pub item: i64,
        /// The value read for the current item; `LoadObject`'s `type`.
        pub value: i64,
        /// `LoadObject`'s `order`.
        pub order: u64,
        /// `previous_modification_count`: the list's modifications before the valuator.
        pub previous_modification_count: i32,
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDScriptListServices" ["script_list"] => control::Services {
        getinteger,
        gettype,
        pushinteger,
        pushnull,
    };
}

/// `ScriptList::ScriptList`: a new owner for a native `ScriptList`.
#[allow(unsafe_code, reason = "the native facade's constructor export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_list_new() -> *mut List {
    Box::into_raw(Box::new(List::default()))
}

/// `ScriptList::~ScriptList`.
/// # Safety
/// `list` is an owner from [`openttd_rust_list_new`] that no reference reaches again.
#[allow(unsafe_code, reason = "the native facade frees the owner it holds")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_destroy(list: *mut List) {
    // SAFETY: module contract; the facade's `unique_ptr` destroys each owner once.
    drop(unsafe { Box::from_raw(list) });
}

/// The list's modification count, for the comparison fixture and the ABI probe.
/// # Safety
/// Module contract.
#[allow(
    unsafe_code,
    reason = "the native fixtures read the counter of the list they own"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_token(list: *const List) -> i32 {
    // SAFETY: module contract.
    unsafe { (*list).modifications }
}

/// `ScriptList::HasItem`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_has_item(list: *const List, item: i64) -> u8 {
    // SAFETY: module contract.
    u8::from(unsafe { &*list }.has_item(item))
}

/// `ScriptList::Clear`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_clear(list: *mut List) {
    // SAFETY: module contract.
    unsafe { &mut *list }.clear();
}

/// `ScriptList::AddItem`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_add_item(list: *mut List, item: i64, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.add_item(item, value);
}

/// `ScriptList::RemoveItem`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_item(list: *mut List, item: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_item(item);
}

/// `ScriptList::Begin`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_begin(list: *mut List) -> i64 {
    // SAFETY: module contract.
    unsafe { &mut *list }.begin()
}

/// `ScriptList::Next`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_next(list: *mut List) -> i64 {
    // SAFETY: module contract.
    unsafe { &mut *list }.next()
}

/// `ScriptList::IsEmpty`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_is_empty(list: *const List) -> u8 {
    // SAFETY: module contract.
    u8::from(unsafe { &*list }.is_empty())
}

/// `ScriptList::IsEnd`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_is_end(list: *mut List) -> u8 {
    // SAFETY: module contract.
    u8::from(unsafe { &mut *list }.is_end())
}

/// `ScriptList::Count`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_count(list: *const List) -> i64 {
    // SAFETY: module contract.
    unsafe { &*list }.count()
}

/// `ScriptList::GetValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_get_value(list: *const List, item: i64) -> i64 {
    // SAFETY: module contract.
    unsafe { &*list }.get_value(item)
}

/// `ScriptList::SetValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_set_value(list: *mut List, item: i64, value: i64) -> u8 {
    // SAFETY: module contract.
    u8::from(unsafe { &mut *list }.set_value(item, value))
}

/// `ScriptList::Sort`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_sort(list: *mut List, sorter: i32, ascending: u8) {
    // SAFETY: module contract.
    unsafe { &mut *list }.sort(SorterType(sorter), ascending != 0);
}

/// `ScriptList::AddList`.
/// # Safety
/// Module contract; `list` may be `this`.
#[allow(
    unsafe_code,
    reason = "the native facade's export and its two list borrows"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_add_list(this: *mut List, list: *const List) {
    // SAFETY: module contract; the second borrow exists only for another list.
    let list = (!ptr::eq(this, list)).then(|| unsafe { &*list });
    // SAFETY: module contract.
    unsafe { &mut *this }.add_list(list);
}

/// `ScriptList::SwapList`.
/// # Safety
/// Module contract; `list` may be `this`.
#[allow(
    unsafe_code,
    reason = "the native facade's export and its two list borrows"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_swap_list(this: *mut List, list: *mut List) {
    // SAFETY: module contract; the second borrow exists only for another list.
    let list = (!ptr::eq(this, list)).then(|| unsafe { &mut *list });
    // SAFETY: module contract.
    unsafe { &mut *this }.swap_list(list);
}

/// `ScriptList::RemoveAboveValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_above_value(list: *mut List, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_above_value(value);
}

/// `ScriptList::RemoveBelowValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_below_value(list: *mut List, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_below_value(value);
}

/// `ScriptList::RemoveBetweenValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_between_value(
    list: *mut List,
    start: i64,
    end: i64,
) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_between_value(start, end);
}

/// `ScriptList::RemoveValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_value(list: *mut List, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_value(value);
}

/// `ScriptList::RemoveTop`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_top(list: *mut List, count: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_top(count);
}

/// `ScriptList::RemoveBottom`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_bottom(list: *mut List, count: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.remove_bottom(count);
}

/// `ScriptList::RemoveList`.
/// # Safety
/// Module contract; `list` may be `this`.
#[allow(
    unsafe_code,
    reason = "the native facade's export and its two list borrows"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_remove_list(this: *mut List, list: *const List) {
    // SAFETY: module contract; the second borrow exists only for another list.
    let list = (!ptr::eq(this, list)).then(|| unsafe { &*list });
    // SAFETY: module contract.
    unsafe { &mut *this }.remove_list(list);
}

/// `ScriptList::KeepAboveValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_above_value(list: *mut List, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.keep_above_value(value);
}

/// `ScriptList::KeepBelowValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_below_value(list: *mut List, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.keep_below_value(value);
}

/// `ScriptList::KeepBetweenValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_between_value(
    list: *mut List,
    start: i64,
    end: i64,
) {
    // SAFETY: module contract.
    unsafe { &mut *list }.keep_between_value(start, end);
}

/// `ScriptList::KeepValue`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_value(list: *mut List, value: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.keep_value(value);
}

/// `ScriptList::KeepTop`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_top(list: *mut List, count: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.keep_top(count);
}

/// `ScriptList::KeepBottom`.
/// # Safety
/// Module contract.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_bottom(list: *mut List, count: i64) {
    // SAFETY: module contract.
    unsafe { &mut *list }.keep_bottom(count);
}

/// `ScriptList::KeepList`.
/// # Safety
/// Module contract; `list` may be `this`.
#[allow(
    unsafe_code,
    reason = "the native facade's export and its two list borrows"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_keep_list(this: *mut List, list: *const List) {
    // SAFETY: module contract; the second borrow exists only for another list.
    let list = (!ptr::eq(this, list)).then(|| unsafe { &*list });
    // SAFETY: module contract.
    unsafe { &mut *this }.keep_list(list);
}

/// `ScriptList::CopyList`.
/// # Safety
/// Module contract; `list` may be `this`.
#[allow(
    unsafe_code,
    reason = "the native facade's export and its two list borrows"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_copy_list(this: *mut List, list: *const List) {
    // SAFETY: module contract; the second borrow exists only for another list.
    let list = (!ptr::eq(this, list)).then(|| unsafe { &*list });
    // SAFETY: module contract.
    unsafe { &mut *this }.copy_list(list);
}

#[cfg(test)]
mod tests {
    use super::{List, ScriptListSet};
    use std::collections::BTreeSet;

    /// The value index orders, finds and moves pairs as `std::set` does, checked against
    /// `BTreeSet` over a fixed sequence of inserts, erases and value changes.
    #[test]
    fn value_set_matches_an_ordered_set() {
        let mut set = ScriptListSet::new();
        let mut expected = BTreeSet::new();
        let mut state = 1_u64;
        for _ in 0..20_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let item = (state >> 40).cast_signed() % 300 - 150;
            let value = (state >> 20).cast_signed() % 7 - 3;
            let present = expected.iter().find(|&&(_, i)| i == item).copied();
            match (state >> 60, present) {
                (0..=7, None) => {
                    set.insert((value, item));
                    expected.insert((value, item));
                }
                (0..=11, Some(key)) => {
                    set.set_value(key, value);
                    expected.remove(&key);
                    expected.insert((value, item));
                }
                (_, Some(key)) => {
                    set.remove(key);
                    expected.remove(&key);
                }
                (_, None) => {}
            }
            assert_eq!(set.first(), expected.first().copied());
            assert_eq!(set.last(), expected.last().copied());
            let probe = (value, item);
            assert_eq!(set.contains(probe), expected.contains(&probe));
            assert_eq!(
                set.after(probe),
                expected.range(probe..).find(|&&k| k > probe).copied()
            );
            assert_eq!(
                set.before(probe),
                expected.range(..probe).next_back().copied()
            );
            assert_eq!(set.is_empty(), expected.is_empty());
        }
    }

    /// A value change moves the item's node: the arena does not grow.
    #[test]
    fn value_change_reuses_the_node() {
        let mut set = ScriptListSet::new();
        for item in 0..100 {
            set.insert((item, item));
        }
        let capacity = set.nodes.capacity();
        set.set_value((2, 2), 102);
        assert_eq!(set.nodes.len(), 100);
        assert_eq!(set.nodes.capacity(), capacity);
        assert_eq!(set.last(), Some((102, 2)));
    }

    /// Keys in item order, which a script can choose, keep the tree within the AVL height
    /// bound; erased nodes leave no slot behind, and `clear` releases the storage.
    #[test]
    fn value_set_stays_balanced_and_compact() {
        let mut set = ScriptListSet::new();
        for item in 0..300_000 {
            set.insert((item, item));
        }
        assert!(set.height(set.root) <= 27);
        set.set_value((150_000, 150_000), -1);
        assert_eq!(set.first(), Some((-1, 150_000)));
        for item in 0..1_000 {
            set.remove((item, item));
        }
        assert_eq!(set.nodes.len(), 299_000);
        assert!(set.contains((299_999, 299_999)) && !set.contains((999, 999)));
        set.clear();
        assert_eq!(set.nodes.capacity(), 0);
    }

    #[test]
    fn modification_token_wraps() {
        let mut list = List {
            modifications: i32::MAX,
            ..List::default()
        };
        list.add_item(1, 0);
        assert_eq!(list.modifications, i32::MIN);
        assert!(list.set_value(1, 1));
        assert_eq!(list.modifications, i32::MIN + 1);
    }
}
