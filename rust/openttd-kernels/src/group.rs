/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `group.h`: base class for groups and group functions.
//!
//! The group pool's items are the [`Group`] records themselves; no C++ shell exists, and the generated declarations are C++'s
//! `Group` and `GroupStatistics`, which C++ reads in place. `fleet.rs` holds the bodies of
//! `group_cmd.cpp`.
//!
//! Contract: every access runs with the game-state mutex held. A [`GroupRef`] is live from the
//! lookup or allocation that returns it until its deletion, and a [`GroupStatisticsRef`] as
//! long as the group or company that holds the statistics. Each access is one field-sized load
//! or store, or one operation on a name, children set or engine count, that leaves no
//! reference.
#![deny(unsafe_code)]

use crate::company_type::{CompanyID, Owner};
use crate::engine_type::EngineID;
use crate::group_type::GroupID;
use crate::industrytype::NativeVec;
use crate::livery::Livery;
use crate::owned_bytes;
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::vehicle_type::VehicleType;

/// Native `GroupFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupFlag(u8);
crate::enum_type::impl_underlying!(GroupFlag, u8);

impl GroupFlag {
    /// If set, the global autoreplace has no effect on the group
    pub const ReplaceProtection: Self = Self(0);
    /// If set, autoreplace will perform wagon removal on vehicles in this group.
    pub const ReplaceWagonRemoval: Self = Self(1);
}

/// Native `GroupFlags`, retaining every underlying `u8` mask.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupFlags(u8);
crate::strong_typedef_type::impl_base!(GroupFlags, u8; from_base);

crate::base_bitset_type::impl_enum_bitset!(
    GroupFlags, GroupFlag, u8;
    EMPTY, from_element, test, set_mut, reset_mut, is_any;
    bitset_ops
);

/// `IsDefaultGroupID`: checks if a `GroupID` stands for default vehicles of a company.
#[must_use]
pub fn is_default_group_id(index: GroupID) -> bool {
    index == GroupID::DEFAULT_GROUP
}

/// `IsAllGroupID`: checks if a `GroupID` stands for all vehicles of a company.
#[must_use]
pub fn is_all_group_id(id_g: GroupID) -> bool {
    id_g == GroupID::ALL_GROUP
}

crate::abi::shared_records! {
    fn abi_record;
    /// `GroupStatistics::num_engines`' entry: the number of engines of a type.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "GroupEngineCount" ["group"] => pub struct GroupEngineCount {
        /// The engine type.
        pub engine: EngineID => "EngineID",
        /// The number of vehicles of the type.
        pub count: u16,
    }
    /// Statistics and caches on the vehicles in a group.
    #[derive(Debug, Default)]
    "GroupStatistics" ["group"] => pub struct GroupStatistics {
        /// Sum of profits for all vehicles.
        pub profit_last_year: i64 => "Money",
        /// Sum of profits for vehicles considered for profit statistics.
        pub profit_last_year_min_age: i64 => "Money",
        /// Caches the number of engines of each type the company owns, in ascending order of
        /// the engine.
        pub num_engines: NativeVec<GroupEngineCount> => "RustVector<GroupEngineCount>",
        /// Number of vehicles.
        pub num_vehicle: u16,
        /// Number of vehicles considered for profit statistics.
        pub num_vehicle_min_age: u16,
        /// Are any autoreplace rules set?
        pub autoreplace_defined: bool,
        /// Have all autoreplacement finished?
        pub autoreplace_finished: bool,
    }
    /// Group data.
    #[derive(Debug)]
    "Group" ["group"] => pub struct Group {
        /// `PoolItem::index`: the group's slot.
        pub index: GroupID => "GroupID",
        /// Group Name.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Group Owner.
        pub owner: Owner => "Owner",
        /// Vehicle type of the group.
        pub vehicle_type: VehicleType => "VehicleType",
        /// Group flags.
        pub flags: GroupFlags => "GroupFlags",
        /// Custom colour scheme for vehicles in this group.
        pub livery: Livery => "Livery",
        /// NOSAVE: Statistics and caches on the vehicles in the group.
        pub statistics: GroupStatistics,
        /// NOSAVE: child groups belonging to this group, in ascending order.
        pub children: NativeVec<GroupID> => "RustVector<GroupID>",
        /// NOSAVE: Is this group folded in the group view?
        pub folded: bool,
        /// Parent group.
        pub parent: GroupID => "GroupID",
        /// Per-company group number.
        pub number: u16,
    }
}

impl Group {
    /// `Group()`: the members' defaults, in slot `index`.
    pub(crate) fn new(index: GroupID) -> Self {
        Self {
            index,
            name: NativeVec::new(),
            owner: Owner::INVALID_OWNER,
            vehicle_type: VehicleType::VEH_INVALID,
            flags: GroupFlags::EMPTY,
            livery: Livery::default(),
            statistics: GroupStatistics::default(),
            children: NativeVec::new(),
            folded: false,
            parent: GroupID::Invalid,
            number: 0,
        }
    }
}

pool_record!(Group, GroupID(u16), "Group", 16);

/// `_group_pool`: pool of groups.
pub(crate) static GROUP_POOL: RecordPool<Group> = RecordPool::new();

/// `_group_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_group_pool() -> *mut PoolCore {
    GROUP_POOL.core()
}

/// A live [`Group`], read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupRef(pub(crate) *mut Group);

/// The cursor `for (const GroupID &childgroup : g->children)` walks: each step looks up the
/// first child after the last one, so no borrow of the set lives across the loop body.
#[derive(Debug)]
pub struct Children {
    group: GroupRef,
    last: Option<GroupID>,
}

impl Iterator for Children {
    type Item = GroupID;
    #[expect(unsafe_code, reason = "reads a live group's children")]
    fn next(&mut self) -> Option<GroupID> {
        // SAFETY: The module's contract: the group outlives the walk; the set is borrowed for
        // this lookup only.
        let children = unsafe { &(*self.group.0).children };
        let next = self
            .last
            .map_or(0, |last| children.partition_point(|&child| child <= last));
        self.last = Some(*children.get(next)?);
        self.last
    }
}

impl GroupRef {
    /// `Group::Get(index)`, with the pool's assertion.
    #[must_use]
    pub fn get(index: GroupID) -> Self {
        Self(GROUP_POOL.get(index))
    }
    /// `Group::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: GroupID) -> Option<Self> {
        GROUP_POOL.get_if_valid(index).map(Self)
    }
    /// The record, for C++.
    #[must_use]
    pub const fn as_ptr(self) -> *const Group {
        self.0
    }
    /// `Group::IsValidID(index)`.
    #[must_use]
    pub fn is_valid_id(index: GroupID) -> bool {
        Self::get_if_valid(index).is_some()
    }
    /// `Group::Iterate()`: every group in ascending index order. A body may delete the group
    /// it visits.
    pub fn iterate() -> impl Iterator<Item = Self> {
        GROUP_POOL.iter().map(Self)
    }
    /// `Group::CanAllocateItem()`.
    pub(crate) fn can_allocate_item() -> bool {
        GROUP_POOL.can_allocate(1)
    }
    /// `new Group(owner, vehicle_type)`.
    pub(crate) fn allocate(owner: CompanyID, vehicle_type: VehicleType) -> Self {
        Self(GROUP_POOL.allocate(|index| Group {
            owner,
            vehicle_type,
            ..Group::new(index)
        }))
    }
    /// `g->children`, walked by cursor.
    #[must_use]
    pub const fn children(self) -> Children {
        Children {
            group: self,
            last: None,
        }
    }
}

impl GroupRef {
    record_accessors! {
        self => self.0;
        /// `PoolItem::index`: the group's slot.
        @public get index: GroupID;
        /// Group Owner.
        @public both owner, set_owner: Owner;
        /// Vehicle type of the group.
        @public get vehicle_type: VehicleType;
        /// Group flags.
        @public both flags, set_flags: GroupFlags;
        /// Is this group folded in the group view?
        @public both folded, set_folded: bool;
        /// Parent group.
        @public both parent, set_parent: GroupID;
        /// Per-company group number.
        @public both number, set_number: u16;
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live group")]
impl GroupRef {
    /// `&livery`.
    pub(crate) fn livery(self) -> *mut Livery {
        // SAFETY: A place of the live record; no reference is made.
        unsafe { &raw mut (*self.0).livery }
    }
    /// `g->livery`: a copy of the group's livery.
    #[must_use]
    pub fn read_livery(self) -> Livery {
        // SAFETY: `self.livery()` points to the live record's livery field.
        unsafe { self.livery().read() }
    }
    /// `statistics`.
    pub(crate) fn statistics(self) -> GroupStatisticsRef {
        // SAFETY: As `livery`.
        GroupStatisticsRef(unsafe { &raw mut (*self.0).statistics })
    }
    /// `FlatSet<GroupID> children = g->children`.
    pub(crate) fn children_copy(self) -> Vec<GroupID> {
        // SAFETY: The live record; the set is borrowed for the copy only.
        unsafe { &(*self.0).children }.to_vec()
    }
    /// `children.insert(id)`.
    pub(crate) fn insert_child(self, id: GroupID) {
        // SAFETY: The live record; the set is borrowed for this insertion only.
        let children = unsafe { &mut (*self.0).children };
        if let Err(at) = children.binary_search(&id) {
            children.insert(at, id);
        }
    }
    /// `children.erase(id)`.
    pub(crate) fn erase_child(self, id: GroupID) {
        // SAFETY: The live record; the set is borrowed for this removal only.
        let children = unsafe { &mut (*self.0).children };
        if let Ok(at) = children.binary_search(&id) {
            children.edit(|children| children.remove(at));
        }
    }
    /// `name`, until it is assigned or the group deleted.
    pub(crate) fn name(self) -> ByteSpan {
        // SAFETY: The live record's name; the borrow ends with the call.
        ByteSpan::of(unsafe { (*self.0).name.as_slice() })
    }
    /// `name = value`, an empty `value` for `name.clear()`.
    pub(crate) fn set_name(self, value: &[u8]) {
        // SAFETY: The live record's name; the caller's bytes are readable for the call.
        unsafe { owned_bytes::assign(&raw mut (*self.0).name, ByteSpan::of(value)) };
    }
    /// `delete this`: the record is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { GROUP_POOL.delete(self.0) };
    }
}

/// A live [`GroupStatistics`], a member of its group or company, read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupStatisticsRef(pub(crate) *mut GroupStatistics);

impl GroupStatisticsRef {
    record_accessors! {
        self => self.0;
        both profit_last_year, set_profit_last_year: i64;
        both profit_last_year_min_age, set_profit_last_year_min_age: i64;
        /// Number of vehicles within the group.
        @public both num_vehicle, set_num_vehicle: u16;
        both num_vehicle_min_age, set_num_vehicle_min_age: u16;
        /// Are any autoreplace rules set?
        @public both autoreplace_defined, set_autoreplace_defined: bool;
        /// Have all autoreplacement finished?
        @public both autoreplace_finished, set_autoreplace_finished: bool;
    }
}

#[expect(unsafe_code, reason = "field-sized access to live statistics")]
impl GroupStatisticsRef {
    /// `num_engines[engine] += delta`, which inserts a zero entry first and wraps at the
    /// `uint16_t` width.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`uint16_t += int` converts the sum to `uint16_t`, as the original's map entry"
    )]
    pub(crate) fn add_num_engines(self, engine: EngineID, delta: i32) {
        // SAFETY: The live record; the counts are borrowed for this update only.
        let counts = unsafe { &mut (*self.0).num_engines };
        let at = match counts.binary_search_by_key(&engine, |entry| entry.engine) {
            Ok(at) => at,
            Err(at) => {
                counts.insert(at, GroupEngineCount { engine, count: 0 });
                at
            }
        };
        counts[at].count = counts[at].count.wrapping_add(delta as u16);
    }
    /// `GetNumEngines`: get number of vehicles of a specific engine ID.
    pub(crate) fn get_num_engines(self, engine: EngineID) -> u16 {
        // SAFETY: The live record; the counts are borrowed for the lookup only.
        let counts = unsafe { &(*self.0).num_engines };
        counts
            .binary_search_by_key(&engine, |entry| entry.engine)
            .map_or(0, |at| counts[at].count)
    }
    /// `Clear`: clear all caches.
    pub(crate) fn clear(self) {
        self.set_num_vehicle(0);
        self.set_profit_last_year(0);
        self.set_num_vehicle_min_age(0);
        self.set_profit_last_year_min_age(0);

        /* This is also called when NewGRF change. So the number of engines might have changed. Reset. */
        // SAFETY: The live record; the counts are borrowed for the clear only.
        unsafe { &mut (*self.0).num_engines }.clear();
    }
}

impl GroupStatisticsRef {
    /// `ClearProfits`.
    pub(crate) fn clear_profits(self) {
        self.set_profit_last_year(0);

        self.set_num_vehicle_min_age(0);
        self.set_profit_last_year_min_age(0);
    }
    /// `ClearAutoreplace`.
    pub(crate) fn clear_autoreplace(self) {
        self.set_autoreplace_defined(false);
        self.set_autoreplace_finished(false);
    }
}

/// The production pool in a test.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{GROUP_POOL, Group, GroupRef};
    use crate::pool::RecordPool;

    /// The tested pool's groups, which are deleted when this is dropped.
    pub(crate) struct TestGroups(&'static RecordPool<Group>);

    impl TestGroups {
        /// The production pool, which holds no group.
        pub(crate) fn new() -> Self {
            assert_eq!(GROUP_POOL.num_items(), 0);
            Self(&GROUP_POOL)
        }

        /// A new group in the lowest free slot, changed by `edit`.
        pub(crate) fn add(&self, edit: impl FnOnce(&mut Group)) -> GroupRef {
            assert!(self.0.can_allocate(1));
            GroupRef(self.0.allocate(|index| {
                let mut g = Group::new(index);
                edit(&mut g);
                g
            }))
        }
    }

    impl TestGroups {
        /// Delete the groups.
        pub(crate) fn clear(&self) {
            self.0.clean();
        }
    }

    impl Drop for TestGroups {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}

#[cfg(test)]
mod tests;
