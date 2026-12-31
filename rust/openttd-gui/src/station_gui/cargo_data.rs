/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The tree of cargo rows in the window of a station (`CargoDataEntry` of `station_gui.cpp`).
//!
//! The original's entries point at their parents. Here an entry owns its children and nothing else,
//! and a row is named by its path: the IDs from the cargo down to the entry.

use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::gui_api::{StationRef, str_natural_compare};
use openttd_kernels::station_type::StationID;
use std::cmp::Ordering;

/// `SortOrder`: whether the entries of a column are shown in ascending order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SortOrder {
    Descending,
    Ascending,
}

/// `CargoSortType`, of the two that a player can choose. The others are how the original finds an
/// entry by its ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CargoSortType {
    /// by the same principle the entries are being grouped
    AsGrouping,
    /// by amount of cargo
    Count,
}

/// The ID of an entry: a cargo in the first column, and a station in the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct EntryID(u16);

impl EntryID {
    /// `GetStation`: the station ID for this entry.
    pub(super) const fn station(self) -> StationID {
        StationID::from_base(self.0)
    }

    /// `GetCargo`: the cargo type for this entry.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original reads the cargo, a uint8_t, of its union"
    )]
    pub(super) const fn cargo(self) -> CargoType {
        CargoType::from_base(self.0 as u8)
    }
}

impl From<StationID> for EntryID {
    fn from(station: StationID) -> Self {
        Self(station.base())
    }
}

impl From<CargoType> for EntryID {
    fn from(cargo: CargoType) -> Self {
        Self(cargo.base().into())
    }
}

/// `StationViewWindow::NUM_COLUMNS`: number of "columns" in the cargo view: cargo, from, via, to.
pub(super) const NUM_COLUMNS: usize = 4;

/// The path of an entry from the root of its tree: the ID of its ancestor in each column, and its
/// own.
#[derive(Clone, Copy, Debug)]
pub(super) struct RowPath {
    ids: [EntryID; NUM_COLUMNS],
    len: usize,
}

impl RowPath {
    /// The path of the root.
    pub(super) const ROOT: Self = Self {
        ids: [EntryID(0); NUM_COLUMNS],
        len: 0,
    };

    /// The path of a child of this entry.
    pub(super) fn child(mut self, id: EntryID) -> Self {
        self.ids[self.len] = id;
        self.len += 1;
        self
    }

    /// The IDs, from the cargo on.
    pub(super) fn ids(&self) -> &[EntryID] {
        &self.ids[..self.len]
    }
}

/// `CargoDataEntry`: a cargo data entry representing one possible row in the station view window's
/// top part. Cargo data entries form a tree where each entry can have several children. Parents
/// keep track of the sums of their children's cargo counts.
#[derive(Debug)]
pub(super) struct CargoDataEntry {
    /// ID of the station or the cargo this entry is associated with.
    id: EntryID,
    /// If there are transfers for this cargo.
    transfers: bool,
    /// the number of subentries belonging to this entry, at any depth.
    num_children: u32,
    /// sum of counts of all children or amount of cargo for this entry.
    count: u32,
    /// the children of this entry, ascending by ID.
    children: Vec<Self>,
}

impl CargoDataEntry {
    /// The root of a tree, or an entry without children.
    pub(super) const fn new(id: EntryID) -> Self {
        Self {
            id,
            transfers: false,
            num_children: 0,
            count: 0,
            children: Vec::new(),
        }
    }

    /// The root of a tree.
    pub(super) const fn root() -> Self {
        Self::new(EntryID(StationID::INVALID.base()))
    }

    pub(super) const fn id(&self) -> EntryID {
        self.id
    }

    /// `GetCount`: get the cargo count for this entry.
    pub(super) const fn count(&self) -> u32 {
        self.count
    }

    /// `GetNumChildren`: get the number of children for this entry.
    pub(super) const fn num_children(&self) -> u32 {
        self.num_children
    }

    /// `HasTransfers`: has this entry transfers.
    pub(super) const fn has_transfers(&self) -> bool {
        self.transfers
    }

    /// The children, ascending by ID.
    pub(super) fn children(&self) -> &[Self] {
        &self.children
    }

    fn find(&self, id: EntryID) -> Result<usize, usize> {
        self.children.binary_search_by_key(&id, Self::id)
    }

    /// `Retrieve`: retrieve a child for the given ID, or none if it doesn't exist.
    pub(super) fn retrieve(&self, id: EntryID) -> Option<&Self> {
        self.find(id).ok().map(|place| &self.children[place])
    }

    /// Insert the entry of a path below this one, unless it exists, and add `count` to it: what
    /// `InsertOrRetrieve` does at each step of the path, and then `Update`. The counts of this entry
    /// and of those between change with it. Returns how many entries are new.
    pub(super) fn add(&mut self, path: &[EntryID], count: u32) -> u32 {
        self.count = self.count.wrapping_add(count);
        let Some((&id, rest)) = path.split_first() else {
            return 0;
        };
        let (place, new) = match self.find(id) {
            Ok(place) => (place, 0),
            Err(place) => {
                self.children.insert(place, Self::new(id));
                (place, 1)
            }
        };
        let inserted = new + self.children[place].add(rest, count);
        self.num_children += inserted;
        inserted
    }

    /// `SetTransfers` of a child: set the transfers state.
    pub(super) fn set_transfers_of(&mut self, id: EntryID, value: bool) {
        if let Ok(place) = self.find(id) {
            self.children[place].transfers = value;
        }
    }

    /// Insert a child, with its own children, that does not exist yet.
    pub(super) fn insert(&mut self, child: Self) {
        if let Err(place) = self.find(child.id) {
            self.children.insert(place, child);
        }
    }

    /// Insert a child, or add the counts of its children to those of the child that is there: what
    /// going on with the entry that `InsertOrRetrieve` returned does in the original.
    pub(super) fn merge(&mut self, child: Self) {
        match self.find(child.id) {
            Ok(place) => {
                for grandchild in child.children {
                    self.children[place].add(&[grandchild.id], grandchild.count);
                }
            }
            Err(place) => self.children.insert(place, child),
        }
    }

    /// `Remove`: remove a child, if it exists. The original leaves the counts as they are.
    pub(super) fn remove(&mut self, id: EntryID) {
        if let Ok(place) = self.find(id) {
            self.children.remove(place);
        }
    }

    /// `HandleCargoWaitingClick`: expand or collapse the row of a path below this entry. Nothing
    /// happens if its parent is no longer expanded, where the original's pointer dangles.
    pub(super) fn toggle(&mut self, path: &[EntryID]) {
        let Some((&id, parents)) = path.split_last() else {
            return;
        };
        let mut filter = self;
        for &parent in parents {
            let Ok(place) = filter.find(parent) else {
                return;
            };
            filter = &mut filter.children[place];
        }
        if filter.retrieve(id).is_some() {
            filter.remove(id);
        } else {
            filter.insert(Self::new(id));
        }
    }

    /// `Resort`: the children in the order in which a column shows them. The cargoes of the first
    /// column are shown by their IDs, as `children` has them.
    pub(super) fn sorted(&self, r#type: CargoSortType, order: SortOrder) -> Vec<&Self> {
        let mut children: Vec<&Self> = self.children.iter().collect();
        children.sort_by(|a, b| {
            let (st1, st2) = (a.id.station(), b.id.station());
            match r#type {
                CargoSortType::AsGrouping => sort_station(st1, st2, order),
                CargoSortType::Count => match directed(a.count.cmp(&b.count), order) {
                    Ordering::Equal => sort_station(st1, st2, order),
                    counts => counts,
                },
            }
        });
        children
    }
}

/// A comparison in the direction of the order.
const fn directed(ascending: Ordering, order: SortOrder) -> Ordering {
    match order {
        SortOrder::Ascending => ascending,
        SortOrder::Descending => ascending.reverse(),
    }
}

/// `CargoSorter::SortStation`: by the name, and by the ID where there is none or the names are
/// equal. An ID without a station stands before all stations, or behind them in descending order.
fn sort_station(st1: StationID, st2: StationID, order: SortOrder) -> Ordering {
    let ascending = match (StationRef::get_if_valid(st1), StationRef::get_if_valid(st2)) {
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (None, None) => st1.cmp(&st2),
        (Some(a), Some(b)) => {
            // Sort by name (natural sorting).
            let res =
                a.with_cached_name(|a| b.with_cached_name(|b| str_natural_compare(a, b, false)));
            res.cmp(&0).then(st1.cmp(&st2))
        }
    };
    directed(ascending, order)
}
