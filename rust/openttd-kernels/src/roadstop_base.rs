/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `roadstop_base.h`: the road stop pool and the status vocabulary.
//!
//! The pool's items are the [`RoadStop`] records themselves, with no C++ shell: the generated
//! declaration is C++'s `RoadStop`. `road_stop.rs` holds the stops' bodies and its contract,
//! which every access here relies on.

use crate::pool::{PoolCore, PoolRecord, RecordPool};
use crate::services::Services;
use crate::station_type::RoadStopID;
use crate::tile_type::TileIndex;

/// Native `RoadStop::RoadStopStatusFlag`, a bit position in the status byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopStatusFlag(u8);

#[allow(
    non_upper_case_globals,
    reason = "the original enumerators of `RoadStop::RoadStopStatusFlag`"
)]
impl RoadStopStatusFlag {
    /// Non-zero when bay 0 is free.
    pub const Bay0Free: Self = Self(0);
    /// Non-zero when bay 1 is free.
    pub const Bay1Free: Self = Self(1);
    /// The entries on this stop are primary, i.e. the ones to delete.
    pub const BaseEntry: Self = Self(6);
    /// Non-zero when the road-stop entry is busy.
    pub const EntryBusy: Self = Self(7);
}

/// Native `RoadStop::RoadStopStatusFlags`; retains all eight status bits.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadStopStatusFlags(u8);
crate::strong_typedef_type::impl_base!(RoadStopStatusFlags, u8);

impl RoadStopStatusFlags {
    /// A set containing one status bit position.
    #[must_use]
    pub const fn from_element(element: RoadStopStatusFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }

    /// Native `EnumBitSet::Test`.
    #[must_use]
    pub const fn test(self, element: RoadStopStatusFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }

    /// Native `EnumBitSet::Any`.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Native `BaseBitSet::Set`: set the named flag, preserving every other status bit.
    #[must_use]
    pub const fn set(self, element: RoadStopStatusFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(self.0, element.0))
    }

    /// Native `BaseBitSet::Reset`: reset the named flag, preserving every other status bit.
    #[must_use]
    pub const fn reset(self, element: RoadStopStatusFlag) -> Self {
        Self(crate::base_bitset_type::reset_u8(self.0, element.0))
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// `RoadStop::Entry`: container for each entry point of a drive through road stop.
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    "OpenTTDRoadStopEntry" ["roadstop_base"] => pub struct Entry {
        /// The length of the stop in tile 'units'.
        pub length: u16,
        /// The amount of occupied stop in tile 'units'.
        pub occupied: u16,
    }
    /// `RoadStop::Entries`: container for both east and west entry points.
    #[derive(Default)]
    "OpenTTDRoadStopEntries" ["roadstop_base"] => pub struct Entries {
        /// Information for vehicles that entered from the east.
        pub east: Entry,
        /// Information for vehicles that entered from the west.
        pub west: Entry,
    }
    /// `RoadStop`: a Stop for a Road Vehicle.
    "RoadStop" ["roadstop_base"] => pub struct RoadStop {
        /// `PoolItem::index`: the stop's slot.
        pub index: RoadStopID => "RoadStopID",
        /// Current status of the Stop.
        pub status: RoadStopStatusFlags => "RoadStopStatusFlags",
        /// Position on the map.
        pub xy: TileIndex => "TileIndex",
        /// Next stop of the given type at this station. While a save loads it holds the
        /// reference number until pointer fixing.
        pub next: *mut RoadStop,
        /// The drive-through entries every stop of a line points at, which the line's
        /// `BaseEntry` stop owns; null for a bay.
        pub entries: *mut Entries,
    }
}

impl RoadStop {
    /// `RoadStop(tile)`: initializes a `RoadStop`, with both bays free, in slot `index`.
    pub(crate) const fn new(index: RoadStopID, tile: TileIndex) -> Self {
        Self {
            index,
            status: RoadStopStatusFlags::from_element(RoadStopStatusFlag::Bay0Free)
                .set(RoadStopStatusFlag::Bay1Free),
            xy: tile,
            next: std::ptr::null_mut(),
            entries: std::ptr::null_mut(),
        }
    }

    /// `new RoadStop(tile)`.
    pub(crate) fn create(shared: &Services, tile: TileIndex) -> *mut Self {
        ROADSTOP_POOL.allocate(shared, |index| Self::new(index, tile))
    }

    /// `delete this`: the stop is dead afterwards.
    ///
    /// # Safety
    /// `this` is a live stop of the pool, not read after.
    #[expect(unsafe_code, reason = "deletes the caller's live stop")]
    pub(crate) unsafe fn delete(this: *mut Self) {
        // SAFETY: The caller's contract; a stop's `index` is its slot.
        unsafe { ROADSTOP_POOL.delete(this) };
    }
}

/// `RoadStop::~RoadStop`: de-initializes `RoadStop`s.
impl Drop for RoadStop {
    #[expect(unsafe_code, reason = "frees the entries the stop owns")]
    fn drop(&mut self) {
        /* When we are the head we need to free the entries */
        if self.status.test(RoadStopStatusFlag::BaseEntry) && !self.entries.is_null() {
            // SAFETY: The `BaseEntry` stop of a line owns the boxed entries.
            drop(unsafe { Box::from_raw(self.entries) });
        }
    }
}

impl PoolRecord for RoadStop {
    type Index = RoadStopID;
    const NAME: &'static str = "RoadStop";
    const MAX_SIZE: usize = RoadStopID::End.base() as usize;
    const GROWTH_STEP: usize = 32;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> RoadStopID {
        RoadStopID::from_base(index as u16)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut RoadStopID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

/// `_roadstop_pool`: the pool of roadstops.
pub(crate) static ROADSTOP_POOL: RecordPool<RoadStop> = RecordPool::new();

/// `_roadstop_pool`, for C++'s capacity test and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_stop_pool() -> *mut PoolCore {
    ROADSTOP_POOL.core()
}

/// `new RoadStop(tile)`, for the Windows ABI probe.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_road_stop_new(shared: &Services, tile: u32) -> *mut RoadStop {
    RoadStop::create(shared, TileIndex::from_base(tile))
}
