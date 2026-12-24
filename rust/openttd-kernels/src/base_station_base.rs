/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The base station record of `base_station_base.h` and the station pool's statics.
//!
//! [`BaseStation`] is one Rust allocation beside each native `Station` or `Waypoint` shell: the
//! members the two kinds share, which C++ reads in place, then the cargo service state only Rust
//! reaches. The first member of the shell's `BaseStation` creates it, binds it at the shell's
//! pool index and frees it after every other member, so an ID resolves to a live record with
//! loads alone from the start of construction to the end of destruction, in cleaning too.
//!
//! A record pointer is a live record, serialized by the game-state mutex for the synchronous
//! call. Each member access is one field-sized load or store at the original's observation
//! point; no Rust reference to a record is kept across a call that can rename, delete or
//! reenter. `shell` stays the native identity of the members and operations C++ keeps.
//! One pool serves stations and waypoints: [`BaseStation`]'s statics take both,
//! [`Station`]'s and [`Waypoint`]'s only their own kind.

use crate::company_type::{CompanyID, Owner};
use crate::map_func::World;
use crate::pool::{PoolId, TypedPool};
use crate::raw_field::{read_field, write_field};
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::station::{Catchment, StationRect};
use crate::station_service::{CargoFields, Fields, QueueEntry};
use crate::station_type::{BaseStationShell, StationFacilities, StationFacility, StationID};
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::timer_game_calendar::CalendarDate;
use crate::town_type::TownHandle;

/// Native `StationRect::StationRectMode`, retaining the original byte domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationRectMode(u8);
crate::enum_type::impl_underlying!(StationRectMode, u8; from_underlying);
impl StationRectMode {
    /// Test the spread without changing the rectangle.
    pub const ADD_TEST: Self = Self(0);
    /// Try to extend the rectangle within the station spread limit.
    pub const ADD_TRY: Self = Self(1);
    /// Extend the rectangle regardless of the station spread limit.
    pub const ADD_FORCE: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// The members of `BaseStation` that both languages access in place, with
    /// `Waypoint::town_cn`: the prefix of [`BaseStation`].
    #[derive(Debug)]
    "OpenTTDBaseStation" ["base_station"] => pub struct Members {
        /// The native shell, which owns and binds this record.
        pub shell: *mut BaseStationShell => "BaseStation *",
        /// `BaseStation::index`, written once by the shell's constructor.
        pub index: StationID => "StationID",
        /// Base tile of the station.
        pub xy: TileIndex => "TileIndex",
        /// Default name (town area) of station.
        pub string_id: StringID => "StringID",
        /// The town this station is associated with: its native shell. While a save loads it
        /// holds the reference number until pointer fixing.
        pub town: *mut TownHandle => "Town *",
        /// The owner of this station.
        pub owner: Owner => "Owner",
        /// The facilities that this station has.
        pub facilities: StationFacilities => "StationFacilities",
        /// Date of construction.
        pub build_date: CalendarDate => "TimerGameCalendar::Date",
        /// Tile area the train 'station' part covers.
        pub train_station: TileArea => "TileArea",
        /// Delete counter. If greater than 0 then it is decremented until it reaches 0; the
        /// waypoint is then is deleted.
        pub delete_ctr: u8,
        /// NOSAVE: Station spread out rectangle maintained by `StationRect::xxx()` functions.
        pub rect: StationRect => "StationRect",
        /// `Waypoint::town_cn`: the N-1th waypoint for this town (consecutive number). Unused in
        /// a station.
        pub town_cn: u16,
    }
}

/// `BaseStation`: the record of a station or a waypoint. C++ reads its declared prefix.
#[derive(Debug)]
#[repr(C)]
pub struct BaseStation {
    members: Members,
    /// The station-level service scalars.
    pub(crate) fields: Fields,
    /// The Rust-owned part of `Station::goods`.
    pub(crate) cargo: [CargoFields; crate::cargo_type::CargoType::NUM_CARGO.base() as usize],
    /// `Station::loading_vehicles`. Each entry is raw-owned: native iterators retain raw
    /// pointers, so even a temporary `Box` or `&mut` reborrow on a surviving entry would
    /// invalidate them.
    pub(crate) queue: Vec<*mut QueueEntry>,
    /// The catchment and the delivery list.
    pub(crate) catchment: Catchment,
}
crate::abi::declared_prefix!(BaseStation { members: Members });

impl Default for BaseStation {
    /// The original's member initialisers, with no shell and the invalid index.
    fn default() -> Self {
        Self {
            members: Members {
                shell: std::ptr::null_mut(),
                index: StationID::Invalid,
                xy: TileIndex::INVALID_TILE,
                string_id: StringID::INVALID_STRING_ID,
                town: std::ptr::null_mut(),
                owner: Owner::INVALID_OWNER,
                facilities: StationFacilities::EMPTY,
                build_date: CalendarDate::from_base(0),
                train_station: TileArea::new(TileIndex::INVALID_TILE, 0, 0),
                delete_ctr: 0,
                rect: StationRect::default(),
                town_cn: 0,
            },
            fields: Fields::default(),
            cargo: [CargoFields::default();
                crate::cargo_type::CargoType::NUM_CARGO.base() as usize],
            queue: Vec::new(),
            catchment: Catchment::default(),
        }
    }
}

#[cfg(test)]
impl BaseStation {
    /// A new shell's record as its constructor leaves it, for a test pool.
    pub(crate) fn fixture(shell: *mut BaseStationShell, index: StationID) -> Self {
        let mut st = Self::default();
        (st.members.shell, st.members.index) = (shell, index);
        st
    }
}

impl Drop for BaseStation {
    #[expect(unsafe_code, reason = "frees the raw-owned queue nodes")]
    fn drop(&mut self) {
        for entry in self.queue.drain(..) {
            // SAFETY: The record uniquely owns each live, individually allocated entry. Native
            // aliases have ended before the shell's destruction.
            unsafe { drop(Box::from_raw(entry)) };
        }
    }
}

/// A new shell's record, at the original's member initialisers. The shell's constructor writes
/// `shell` and `index` and binds it.
#[expect(unsafe_code, reason = "exports an unmangled C ABI symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_base_station_new() -> *mut BaseStation {
    Box::into_raw(Box::default())
}

/// Delete a shell's record, after the shell retired it.
///
/// # Safety
/// `st` is a live result of `openttd_rust_base_station_new`, deleted once, after its last access.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol and frees a Rust owner"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_base_station_delete(st: *mut BaseStation) {
    // SAFETY: The caller deletes each record exactly once, after its last access.
    unsafe { drop(Box::from_raw(st)) };
}

/// `st->index`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn index(st: *const BaseStation) -> StationID {
    read_field!(st, members.index)
}

/// `st->xy`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn xy(st: *const BaseStation) -> TileIndex {
    read_field!(st, members.xy)
}

/// `st->xy = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_xy(st: *mut BaseStation, value: TileIndex) {
    write_field!(st, members.xy, value);
}

/// `st->string_id`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn string_id(st: *const BaseStation) -> StringID {
    read_field!(st, members.string_id)
}

/// `st->string_id = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_string_id(st: *mut BaseStation, value: StringID) {
    write_field!(st, members.string_id, value);
}

/// `st->owner`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn owner(st: *const BaseStation) -> CompanyID {
    read_field!(st, members.owner)
}

/// `st->owner = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_owner(st: *mut BaseStation, value: CompanyID) {
    write_field!(st, members.owner, value);
}

/// `st->facilities`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn facilities(st: *const BaseStation) -> StationFacilities {
    read_field!(st, members.facilities)
}

/// `st->facilities = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_facilities(st: *mut BaseStation, value: StationFacilities) {
    write_field!(st, members.facilities, value);
}

/// `st->build_date`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn build_date(st: *const BaseStation) -> CalendarDate {
    read_field!(st, members.build_date)
}

/// `st->build_date = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_build_date(st: *mut BaseStation, value: CalendarDate) {
    write_field!(st, members.build_date, value);
}

/// `st->train_station`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn train_station(st: *const BaseStation) -> TileArea {
    read_field!(st, members.train_station)
}

/// `st->train_station = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_train_station(st: *mut BaseStation, value: TileArea) {
    write_field!(st, members.train_station, value);
}

/// `st->delete_ctr`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn delete_ctr(st: *const BaseStation) -> u8 {
    read_field!(st, members.delete_ctr)
}

/// `st->delete_ctr = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_delete_ctr(st: *mut BaseStation, value: u8) {
    write_field!(st, members.delete_ctr, value);
}

/// `st->town_cn`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn town_cn(st: *const BaseStation) -> u16 {
    read_field!(st, members.town_cn)
}

/// `st->town_cn = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_town_cn(st: *mut BaseStation, value: u16) {
    write_field!(st, members.town_cn, value);
}

/// `st->facilities.Set(facilities)`.
pub(crate) fn add_facilities(st: *mut BaseStation, value: StationFacilities) {
    set_facilities(st, facilities(st).with(value));
}

/// `st->facilities.Reset(facilities)`.
pub(crate) fn reset_facilities(st: *mut BaseStation, value: StationFacilities) {
    let kept = facilities(st).base() & !value.base();
    set_facilities(st, StationFacilities::from_base(kept));
}

/// `st->town`.
#[expect(unsafe_code, reason = "a field-sized load of the live record")]
pub(crate) fn town(st: *const BaseStation) -> *const TownHandle {
    read_field!(st, members.town)
}

/// `st->town = value`.
#[expect(unsafe_code, reason = "a field-sized store to the live record")]
pub(crate) fn set_town(st: *mut BaseStation, value: *const TownHandle) {
    write_field!(st, members.town, value.cast_mut());
}

/// `&st->rect`, for immediate access only.
#[expect(unsafe_code, reason = "the address of a member of the live record")]
pub(crate) fn rect(st: *mut BaseStation) -> *mut StationRect {
    // SAFETY: The module's contract: a live record; no reference is created.
    unsafe { &raw mut (*st).members.rect }
}

/// `BaseStation::IsInUse`: check whether the base station currently is in use;
/// in use means that it is not scheduled for deletion and that it still has
/// some facilities left.
pub(crate) fn is_in_use(st: *const BaseStation) -> bool {
    facilities(st).any(
        StationFacilities::from_element(StationFacility::Train)
            .with(StationFacilities::from_element(StationFacility::TruckStop))
            .with(StationFacilities::from_element(StationFacility::BusStop))
            .with(StationFacilities::from_element(StationFacility::Airport))
            .with(StationFacilities::from_element(StationFacility::Dock)),
    )
}

impl PoolId for StationID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

/// Typed view of the station pool: its slots hold each shell and its record.
pub(crate) type Pool = TypedPool<StationID, BaseStation, BaseStationShell>;

/// A table that reaches the station pool's descriptor.
pub(crate) trait StationPoolSource {
    /// `_station_pool`, read in place.
    fn station_pool(&self) -> Pool;
}

impl StationPoolSource for Pool {
    fn station_pool(&self) -> Pool {
        *self
    }
}

impl StationPoolSource for Services {
    #[expect(unsafe_code, reason = "the table's stable native descriptor member")]
    fn station_pool(&self) -> Pool {
        // SAFETY: The table binds the address of the pool's process-lifetime descriptor.
        unsafe { Pool::from_descriptor(*self.station_pool) }
    }
}

/// The pool statics `BaseStation` inherits, over stations and waypoints alike.
impl BaseStation {
    /// `BaseStation::Get(index)`: the record at `index`, which the pool asserts is below its
    /// extent; null in a free slot.
    #[expect(unsafe_code, reason = "reads the live pool descriptor")]
    pub(crate) fn get(s: &(impl StationPoolSource + ?Sized), index: StationID) -> *mut Self {
        // SAFETY: The process-lifetime descriptor, under the module's contract.
        unsafe { s.station_pool().get(index) }
    }

    /// `BaseStation::GetIfValid(index)`, null where there is none.
    #[expect(unsafe_code, reason = "reads the live pool descriptor slot")]
    pub(crate) fn get_if_valid(
        s: &(impl StationPoolSource + ?Sized),
        index: StationID,
    ) -> *mut Self {
        // SAFETY: The process-lifetime descriptor, under the module's contract.
        unsafe { s.station_pool().record(index) }
    }

    /// `BaseStation::GetByTile(tile)`: get the base station belonging to a specific tile.
    pub(crate) fn get_by_tile(world: &World<'_>, tile: TileIndex) -> *mut Self {
        Self::get(world.shared, world.get_station_index(tile))
    }

    /// `BaseStation::GetNumItems()`.
    #[expect(unsafe_code, reason = "reads the live pool descriptor")]
    pub(crate) fn get_num_items(s: &(impl StationPoolSource + ?Sized)) -> usize {
        // SAFETY: The process-lifetime descriptor, under the module's contract.
        unsafe { s.station_pool().num_items() }
    }

    /// `BaseStation::CanAllocateItem()`: whether one more station fits, recording the assertion
    /// credit in the descriptor as `RustPool::CanAllocate` does.
    #[expect(unsafe_code, reason = "updates the live pool descriptor's credit")]
    pub(crate) fn can_allocate_item(s: &(impl StationPoolSource + ?Sized)) -> bool {
        // SAFETY: The process-lifetime descriptor, mutated only under the game-state mutex.
        unsafe { s.station_pool().can_allocate(1) }
    }

    /// `BaseStation::Iterate()`: each record in ascending ID order. Each step rereads the
    /// pool's extent and slots after the previous item's body returned, so the body may delete
    /// the item it visits.
    #[expect(unsafe_code, reason = "iterates the live pool descriptor")]
    pub(crate) fn iterate(
        s: &(impl StationPoolSource + ?Sized),
    ) -> impl Iterator<Item = *mut Self> {
        // SAFETY: The process-lifetime descriptor; each step's reads end before the body runs.
        unsafe { s.station_pool().iter() }.map(|(_, _, record)| record)
    }
}

/// `SpecializedStation<T, Tis_waypoint>`: the statics of a class over the shared pool, so we
/// don't have to test base stations that often. No value exists: both classes' items are
/// [`BaseStation`] records.
pub(crate) enum SpecializedStation<const IS_WAYPOINT: bool> {}
/// `Station`'s statics.
pub(crate) type Station = SpecializedStation<false>;
/// `Waypoint`'s statics.
pub(crate) type Waypoint = SpecializedStation<true>;

impl<const IS_WAYPOINT: bool> SpecializedStation<IS_WAYPOINT> {
    /// `IsExpected`: whether the given station is of this type.
    pub(crate) fn is_expected(st: *const BaseStation) -> bool {
        facilities(st).test(StationFacility::Waypoint) == IS_WAYPOINT
    }

    /// `IsValidID(index)`: whether `index` is a valid index for a station of this type.
    pub(crate) fn is_valid_id(s: &(impl StationPoolSource + ?Sized), index: StationID) -> bool {
        !Self::get_if_valid(s, index).is_null()
    }

    /// `Get(index)`: the record at `index`. It asserts the pool's extent, not the type.
    #[expect(unsafe_code, reason = "reads the live pool descriptor")]
    pub(crate) fn get(s: &(impl StationPoolSource + ?Sized), index: StationID) -> *mut BaseStation {
        // SAFETY: The process-lifetime descriptor, under the module's contract.
        unsafe { s.station_pool().get(index) }
    }

    /// `GetIfValid(index)`: the station if the index is a valid index for this type, else null.
    pub(crate) fn get_if_valid(
        s: &(impl StationPoolSource + ?Sized),
        index: StationID,
    ) -> *mut BaseStation {
        let st = BaseStation::get_if_valid(s, index);
        if st.is_null() || !Self::is_expected(st) {
            return std::ptr::null_mut();
        }
        st
    }

    /// `GetByTile(tile)`: the station of this type belonging to a specific tile, else null.
    pub(crate) fn get_by_tile(world: &World<'_>, tile: TileIndex) -> *mut BaseStation {
        Self::get_if_valid(world.shared, world.get_station_index(tile))
    }

    /// `From(st)`: assert that a base station is of this type.
    pub(crate) fn from(st: *mut BaseStation) -> *mut BaseStation {
        native_assert!(Self::is_expected(st));
        st
    }

    /// `Iterate()`: each valid station of this type, as [`BaseStation::iterate`]; the type is
    /// tested at the step that reaches the slot.
    pub(crate) fn iterate(
        s: &(impl StationPoolSource + ?Sized),
    ) -> impl Iterator<Item = *mut BaseStation> {
        BaseStation::iterate(s).filter(|&st| Self::is_expected(st))
    }

    /// The item of this type a save's reference number names: `Ok(null)` for zero, and the
    /// whole index, tested before it narrows, where it is not valid.
    #[expect(unsafe_code, reason = "reads the live pool descriptor slot")]
    pub(crate) fn resolve_saveload_ref(
        s: &(impl StationPoolSource + ?Sized),
        raw_ref: usize,
    ) -> Result<*mut BaseStation, usize> {
        // SAFETY: The process-lifetime descriptor, under the module's contract.
        let st = unsafe { s.station_pool().resolve_saveload_record(raw_ref) }?;
        if !st.is_null() && !Self::is_expected(st) {
            return Err(raw_ref - 1);
        }
        Ok(st)
    }
}

#[cfg(test)]
mod tests;
