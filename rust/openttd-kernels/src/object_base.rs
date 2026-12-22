/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `object_base.h`: base for all objects. The object pool's items are the [`Object`] records
//! themselves; no C++ shell exists, and the generated declaration is C++'s `Object`, which C++
//! reads in place through a view of the pool. `objects.rs` holds the type counts.
//!
//! Contract: every access runs with the game-state mutex held. An [`ObjectRef`] is live from
//! the lookup or allocation that returns it until its deletion, and each access is one
//! field-sized load or store that leaves no reference.
#![deny(unsafe_code)]

use crate::map_func::World;
use crate::object_type::{ObjectID, ObjectType};
use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::raw_field::{read_field, write_field};
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::timer_game_calendar::CalendarDate;
use crate::town_type::TownHandle;
use std::ptr;

crate::abi::shared_records! {
    fn abi_record;
    /// `Object`: an object, such as transmitter, on the map.
    "Object" ["object_base"] => pub struct Object {
        /// `PoolItem::index`: the object's slot.
        pub index: ObjectID => "ObjectID",
        /// Type of the object.
        pub r#type: ObjectType,
        /// Town the object is built in: its native shell. While a save loads it holds the
        /// reference number until pointer fixing.
        pub town: *mut TownHandle => "Town *",
        /// Location of the object.
        pub location: TileArea => "TileArea",
        /// Date of construction.
        pub build_date: CalendarDate => "TimerGameCalendar::Date",
        /// Colour of the object, for display purpose.
        pub colour: u8,
        /// The view setting for this object.
        pub view: u8,
    }
}

impl Object {
    /// `Object()`: the members' defaults, in slot `index`.
    pub(crate) const fn new(index: ObjectID) -> Self {
        Self {
            index,
            r#type: ObjectType::INVALID_OBJECT_TYPE,
            town: ptr::null_mut(),
            location: TileArea {
                tile: TileIndex::INVALID_TILE,
                w: 0,
                h: 0,
            },
            build_date: CalendarDate::from_base(0),
            colour: 0,
            view: 0,
        }
    }
}

impl PoolRecord for Object {
    type Index = ObjectID;
    const NAME: &'static str = "Object";
    const MAX_SIZE: usize = ObjectID::End.base() as usize;
    const GROWTH_STEP: usize = 64;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> ObjectID {
        ObjectID::from_base(index as u32)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut ObjectID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

impl PoolId for ObjectID {
    fn index(self) -> usize {
        self.base() as usize
    }
}

/// `_object_pool`: the pool with all objects.
pub(crate) static OBJECT_POOL: RecordPool<Object> = RecordPool::new();

/// `_object_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_pool() -> *mut PoolCore {
    OBJECT_POOL.core()
}

/// `Object::Iterate()`: every object in ascending index order. A body may delete the object it
/// visits.
pub(crate) fn iterate_objects() -> impl Iterator<Item = ObjectRef> {
    OBJECT_POOL.iter().map(ObjectRef)
}

/// A live [`Object`], read and written in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ObjectRef(pub(crate) *mut Object);

impl ObjectRef {
    /// `Object::GetByTile`: get the object associated with a tile.
    pub(crate) fn get_by_tile(map: &World<'_>, tile: TileIndex) -> Self {
        Self(OBJECT_POOL.get(crate::object_map::get_object_index(map, tile)))
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live object")]
impl ObjectRef {
    /// `index`.
    pub(crate) fn index(self) -> ObjectID {
        read_field!(self.0, index)
    }
    /// `type`.
    pub(crate) fn r#type(self) -> ObjectType {
        read_field!(self.0, r#type)
    }
    /// `type = value`.
    pub(crate) fn set_type(self, value: ObjectType) {
        write_field!(self.0, r#type, value);
    }
    /// `town`.
    pub(crate) fn town(self) -> *mut TownHandle {
        read_field!(self.0, town)
    }
    /// `town = value`.
    pub(crate) fn set_town(self, value: *mut TownHandle) {
        write_field!(self.0, town, value);
    }
    /// `location`.
    pub(crate) fn location(self) -> TileArea {
        read_field!(self.0, location)
    }
    /// `location = value`.
    pub(crate) fn set_location(self, value: TileArea) {
        write_field!(self.0, location, value);
    }
    /// `location.tile`.
    pub(crate) fn location_tile(self) -> TileIndex {
        read_field!(self.0, location.tile)
    }
    /// `build_date`.
    pub(crate) fn build_date(self) -> CalendarDate {
        read_field!(self.0, build_date)
    }
    /// `build_date = value`.
    pub(crate) fn set_build_date(self, value: CalendarDate) {
        write_field!(self.0, build_date, value);
    }
    /// `colour`.
    pub(crate) fn colour(self) -> u8 {
        read_field!(self.0, colour)
    }
    /// `colour = value`.
    pub(crate) fn set_colour(self, value: u8) {
        write_field!(self.0, colour, value);
    }
    /// `view`.
    pub(crate) fn view(self) -> u8 {
        read_field!(self.0, view)
    }
    /// `delete this`: the object is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { OBJECT_POOL.delete(self.0) };
    }
}

/// The production pool in a test, which holds the lock of the process-wide state.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{OBJECT_POOL, Object, ObjectRef};
    use crate::pool::RecordPool;

    /// The tested pool's objects, which are deleted when this is dropped.
    pub(crate) struct TestObjects(&'static RecordPool<Object>);

    impl TestObjects {
        /// The production pool, which holds no object.
        pub(crate) fn new() -> Self {
            assert_eq!(OBJECT_POOL.num_items(), 0);
            Self(&OBJECT_POOL)
        }

        /// A new object in the lowest free slot, changed by `edit`.
        pub(crate) fn add(&self, edit: impl FnOnce(&mut Object)) -> ObjectRef {
            assert!(self.0.can_allocate(1));
            ObjectRef(self.0.allocate(&crate::test_tables::SHARED, |index| {
                let mut o = Object::new(index);
                edit(&mut o);
                o
            }))
        }
    }

    impl Drop for TestObjects {
        fn drop(&mut self) {
            self.0.clean();
        }
    }
}
