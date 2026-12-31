/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base types for having sorted lists in GUIs (`sortlist_type.h`).
//!
//! A [`GUIList`] is the original's `std::vector` with the flags beside it. It lends its elements as
//! a slice that nobody can change, since only [`GUIList::sort`] orders equal elements as the
//! original does; [`GUIList::set_item`] changes one at its place. What the original stores in the list and Rust does not:
//!
//! - **The functions to sort by.** Pass the one to use to `sort`, by the list's own `sort_type`:
//!   `towns.sort(|a, b| SORTERS[usize::from(sort_type)](a, b, order))`. So one list can change its
//!   set of functions, as the vehicle list does with its grouping, and a sort parameter is a value
//!   that the closure captures.
//! - **The functions to filter by, their type and the flag that turns the filter on.** Pass what to
//!   keep to `filter`, and do not call it where the original's filter is off. A window that lets
//!   the player turn it off (`GetFiltering`, `SetFilterState`) has a `Cell` for that.

use crate::services_assert::native_assert;
use crate::std_sort;
use crate::timer_game_tick::DAY_TICKS;
use openttd_core::impl_enum_bitset;
use std::ops::Deref;

/// `SortListFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SortListFlag(u8);

impl SortListFlag {
    /// sort descending or ascending
    const Desc: Self = Self(0);
    /// instruct the code to resort the list in the next loop
    const Resort: Self = Self(1);
    /// rebuild the sort list
    const Rebuild: Self = Self(2);
}

/// `SortListFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SortListFlags(u8);
impl_enum_bitset!(SortListFlags, SortListFlag, u8; EMPTY, test, set, reset);

crate::abi::shared_records! {
    fn abi_record;
    /// Data structure describing how to show the list (what sort direction and criteria).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "Listing" ["sortlist"] => pub struct Listing {
        /// Ascending/descending
        pub order: bool,
        /// Sorting criteria
        pub criteria: u8,
    }
}

/// List of 'things' `T` to sort in a GUI.
#[derive(Debug)]
pub struct GUIList<T> {
    items: Vec<T>,
    /// used to control sorting/resorting/etc.
    flags: SortListFlags,
    /// what criteria to sort on
    sort_type: u8,
    /// resort list after a given amount of ticks if set
    resort_timer: u16,
}

impl<T> Deref for GUIList<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.items
    }
}

impl<T: Copy> Default for GUIList<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy> GUIList<T> {
    /// An empty list, which neither has to be sorted nor rebuilt.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            items: Vec::new(),
            flags: SortListFlags::EMPTY,
            sort_type: 0,
            resort_timer: 1,
        }
    }

    /// `ResetResortTimer`: reset the resort timer.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original stores Ticks::DAY_TICKS * 10 in a uint16_t"
    )]
    const fn reset_resort_timer(&mut self) {
        // Resort every 10 days
        self.resort_timer = DAY_TICKS as u16 * 10;
    }

    /// `NeedResort`: check if a resort is needed next loop. The resort timer decreases every call
    /// till 0. If 0 is reached, the resort bit is set and the timer reset. Returns whether it was.
    pub fn need_resort(&mut self) -> bool {
        self.resort_timer = self.resort_timer.wrapping_sub(1);
        if self.resort_timer == 0 {
            self.force_resort();
            self.reset_resort_timer();
            return true;
        }
        false
    }

    /// `ForceResort`: force a resort next [`Self::sort`] call.
    pub fn force_resort(&mut self) {
        self.flags = self.flags.set(SortListFlag::Resort);
    }

    /// `Sort`: sort the list, if that is due. `compare` tells whether its first element comes before
    /// its second in ascending order. Returns whether the sequence may have been altered.
    pub fn sort(&mut self, mut compare: impl FnMut(&T, &T) -> bool) -> bool {
        // Do not sort if the resort bit is not set
        if !self.flags.test(SortListFlag::Resort) {
            return false;
        }

        self.flags = self.flags.reset(SortListFlag::Resort);

        self.reset_resort_timer();

        // Do not sort when the list is not sortable
        if self.items.len() < 2 {
            return false;
        }

        if self.flags.test(SortListFlag::Desc) {
            std_sort::sort(&mut self.items, |a, b| compare(b, a));
        } else {
            std_sort::sort(&mut self.items, compare);
        }
        true
    }

    /// `Filter`: remove the elements that `decide` refuses. Returns whether there were any.
    pub fn filter(&mut self, decide: impl FnMut(&T) -> bool) -> bool {
        let before = self.items.len();
        self.items.retain(decide);
        self.items.len() != before
    }

    /// `NeedRebuild`: check if a rebuild is needed.
    #[must_use]
    pub const fn need_rebuild(&self) -> bool {
        self.flags.test(SortListFlag::Rebuild)
    }

    /// `ForceRebuild`: force that a rebuild is needed.
    pub fn force_rebuild(&mut self) {
        self.flags = self.flags.set(SortListFlag::Rebuild);
    }

    /// `reserve`: make room for a rebuild with `capacity` elements, whose iterator cannot tell how
    /// many it has, as that of a pool.
    pub fn reserve(&mut self, capacity: usize) {
        let more = capacity.saturating_sub(self.items.len());
        self.items.reserve(more);
    }

    /// `clear`, `push_back` of each item, and `RebuildDone`: the rebuild, which forces a resort.
    pub fn rebuild(&mut self, items: impl IntoIterator<Item = T>) {
        self.clear();
        self.items.extend(items);
        self.rebuild_done();
    }

    /// `clear`, for a rebuild in steps: what finds an item may enter a window, so the list cannot be
    /// lent to [`Self::rebuild`] meanwhile.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// `push_back`: add an item in a rebuild in steps.
    pub fn push(&mut self, item: T) {
        self.items.push(item);
    }

    /// Change the item at a place, for a rebuild that ends with a pass over the finished list.
    pub fn set_item(&mut self, place: usize, item: T) {
        self.items[place] = item;
    }

    /// Move the item at the place `from` to the place `to`, for a filter in steps.
    pub fn move_item(&mut self, from: usize, to: usize) {
        self.items[to] = self.items[from];
    }

    /// Drop the items behind the first `count`, for a filter in steps.
    pub fn truncate(&mut self, count: usize) {
        self.items.truncate(count);
    }

    /// `clear`, a rebuild of the storage by `fill`, and `RebuildDone`: a rebuild whose items an
    /// iterator cannot give, as those of a tree.
    pub fn rebuild_with(&mut self, fill: impl FnOnce(&mut Vec<T>)) {
        self.clear();
        fill(&mut self.items);
        self.rebuild_done();
    }

    /// `RebuildDone`: notify the sortlist that the rebuild is done. This forces a resort.
    pub fn rebuild_done(&mut self) {
        self.flags = self.flags.reset(SortListFlag::Rebuild);
        self.force_resort();
    }
}

/// What a list needs whose order the player can choose.
impl<T: Copy> GUIList<T> {
    /// `SortType`: get the sorttype of the list.
    #[must_use]
    pub const fn sort_type(&self) -> u8 {
        self.sort_type
    }

    /// `SetSortType`: set the sorttype of the list, which is a place among the `sorters`
    /// functions that the window has to sort by.
    pub fn set_sort_type(&mut self, n_type: u8, sorters: usize) {
        native_assert!(usize::from(n_type) < sorters);
        if self.sort_type != n_type {
            self.force_resort();
            self.sort_type = n_type;
        }
    }

    /// `GetListing`: export current sort conditions.
    #[must_use]
    pub const fn get_listing(&self) -> Listing {
        Listing {
            order: self.is_desc_sort_order(),
            criteria: self.sort_type,
        }
    }

    /// `SetListing`: import sort conditions.
    pub fn set_listing(&mut self, l: Listing) {
        self.flags = if l.order {
            self.flags.set(SortListFlag::Desc)
        } else {
            self.flags.reset(SortListFlag::Desc)
        };
        self.sort_type = l.criteria;
    }

    /// `IsDescSortOrder`: check if the sort order is descending.
    #[must_use]
    pub const fn is_desc_sort_order(&self) -> bool {
        self.flags.test(SortListFlag::Desc)
    }

    /// `ToggleSortOrder`: toggle the sort order. Since that is the worst condition for the sort
    /// function reverse the list here.
    pub fn toggle_sort_order(&mut self) {
        self.set_listing(Listing {
            order: !self.is_desc_sort_order(),
            criteria: self.sort_type,
        });

        self.items.reverse();
    }
}

#[cfg(test)]
mod tests {
    use super::{GUIList, Listing};

    /// 40 elements with only two keys, and their places. `std::sort` moves equal elements, from 17
    /// elements on, and the player sees them in that order.
    fn sorted(order: bool) -> Vec<(u32, u32)> {
        let mut list = GUIList::new();
        list.set_listing(Listing { order, criteria: 0 });
        list.rebuild((0..40).map(|place| (place * 7 % 2, place)));
        assert!(list.sort(|a, b| a.0 < b.0));
        list.to_vec()
    }

    /// Equal elements stand where the original's `std::sort` leaves them, which is not where a
    /// stable sort does.
    #[test]
    fn equal_elements_stand_as_in_the_original() {
        let places = |list: Vec<(u32, u32)>| list.into_iter().map(|e| e.1).collect::<Vec<_>>();
        assert_eq!(places(sorted(false)), ASCENDING);
        assert_eq!(places(sorted(true)), DESCENDING);
    }
    /// What a program with GCC 13's `std::sort` prints for these elements.
    const ASCENDING: [u32; 40] = [
        0, 26, 24, 28, 22, 20, 30, 18, 16, 32, 14, 12, 34, 10, 8, 36, 6, 4, 38, 2, 33, 35, 31, 37,
        29, 27, 39, 25, 23, 21, 19, 17, 15, 13, 11, 9, 7, 5, 3, 1,
    ];
    const DESCENDING: [u32; 40] = [
        1, 39, 37, 35, 33, 31, 29, 27, 25, 23, 21, 19, 17, 15, 13, 3, 5, 7, 9, 11, 6, 0, 38, 2, 36,
        14, 34, 4, 32, 16, 30, 28, 12, 26, 8, 24, 18, 22, 10, 20,
    ];

    /// A list is sorted when that is due and not again until the timer or a change asks for it.
    #[test]
    fn a_list_is_sorted_only_when_it_is_due() {
        let less = |a: &u32, b: &u32| a < b;
        let mut list = GUIList::new();
        assert!(!list.sort(less));
        list.force_rebuild();
        assert!(list.need_rebuild());
        list.rebuild([3, 1, 2]);
        assert!(!list.need_rebuild());
        assert!(list.sort(less));
        assert!(!list.sort(less));

        // 10 days of 74 ticks each.
        let calls = std::iter::repeat_with(|| list.need_resort()).take_while(|due| !due);
        assert_eq!(calls.count(), 739);
        assert!(list.sort(less));

        list.set_sort_type(0, 2);
        assert!(!list.sort(less));
        list.set_sort_type(1, 2);
        assert!(list.sort(less));

        // The order is toggled at once, and needs no sort.
        list.toggle_sort_order();
        assert_eq!(list.sort_type(), 1);
        let listing = list.get_listing();
        assert_eq!((listing.order, listing.criteria), (true, 1));
        assert_eq!(*list, [3, 2, 1]);
        assert!(!list.sort(less));
        list.force_resort();
        assert!(list.sort(less));
        assert_eq!(*list, [3, 2, 1]);

        // Filtering keeps the order. One element is never sorted, and still not due afterwards.
        assert!(list.filter(|&item| item == 2));
        assert!(!list.filter(|&item| item == 2));
        list.force_resort();
        assert!(!list.sort(less));
        assert_eq!(*list, [2]);
    }
}
