/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `cargopacket.h`: the cargo packet pool and the packet constructors.
//!
//! The pool's items are the [`CargoPacket`] records themselves, with no C++ shell: the generated
//! declaration is C++'s `CargoPacket`. `cargo_storage.rs` holds the packets' bodies and its
//! contract, which every access here relies on.

use crate::pool::{PoolCore, PoolId, PoolRecord, RecordPool};
use crate::services_assert::native_assert;
use crate::source_type::Source;
use crate::station_type::StationID;
use crate::tile_type::TileIndex;

/// Native `CargoPacketID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoPacketID(u32);
crate::strong_typedef_type::impl_base!(CargoPacketID, u32);

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (cargopacket.h)"
)]
impl CargoPacketID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(0x00FF_F000);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(0x00FF_FFFF);
}

/// Native `CargoList::MoveToAction`, shared with `VehicleCargoList`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveToAction(u8);
crate::enum_type::impl_underlying!(MoveToAction, u8);
impl MoveToAction {
    /// First movement action.
    pub const MTA_BEGIN: Self = Self(0);
    /// Transfer the cargo to the station.
    pub const MTA_TRANSFER: Self = Self(0);
    /// Deliver the cargo to some town or industry.
    pub const MTA_DELIVER: Self = Self(1);
    /// Keep the cargo in the vehicle.
    pub const MTA_KEEP: Self = Self(2);
    /// Load the cargo from the station.
    pub const MTA_LOAD: Self = Self(3);
    /// End of the movement action range.
    pub const MTA_END: Self = Self(4);
    /// Number of movement actions.
    pub const NUM_MOVE_TO_ACTION: Self = Self::MTA_END;
}

impl PoolId for CargoPacketID {
    fn index(self) -> usize {
        self.base() as usize
    }
}

/// The existing cargo packet record, with vocabulary from `cargopacket.h`.
pub(crate) use crate::cargo_storage::CargoPacket;

impl PoolRecord for CargoPacket {
    type Index = CargoPacketID;
    const NAME: &'static str = "CargoPacket";
    const MAX_SIZE: usize = CargoPacketID::End.base() as usize;
    const GROWTH_STEP: usize = 1024;
    const CACHE: bool = true;

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Tindex{static_cast<Tindex::BaseType>(index)} of the pool's set_index"
    )]
    fn id(index: usize) -> CargoPacketID {
        CargoPacketID::from_base(index as u32)
    }

    #[expect(unsafe_code, reason = "the address of the pool item's field")]
    fn index_address(item: *mut Self) -> *mut CargoPacketID {
        // SAFETY: The pool passes the address of an item; no reference is formed.
        unsafe { &raw mut (*item).index }
    }
}

/// `_cargopacket_pool`: the actual pool with cargo packets.
pub(crate) static CARGOPACKET_POOL: RecordPool<CargoPacket> = RecordPool::new();

/// `_cargopacket_pool`, for C++'s capacity test and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_cargo_packet_pool() -> *mut PoolCore {
    CARGOPACKET_POOL.core()
}

impl CargoPacket {
    /// Maximum number of items in one cargo packet.
    pub const MAX_COUNT: u16 = u16::MAX;

    /// `new CargoPacket(first_station, count, source)`: creates a new cargo packet.
    pub(crate) fn create(
        shared: &crate::services::Services,
        first_station: StationID,
        count: u16,
        source: Source,
    ) -> *mut Self {
        CARGOPACKET_POOL.allocate(shared, |index| {
            native_assert!(count != 0);
            Self {
                count,
                source_id: source.id.base(),
                source_type: source.r#type.to_underlying(),
                first_station: first_station.base(),
                ..Self::new(index)
            }
        })
    }

    /// `new CargoPacket(count, periods_in_transit, first_station, source_xy, feeder_share)`:
    /// creates a new cargo packet. Initializes the fields that cannot be changed later. Used when
    /// loading or splitting packets.
    pub(crate) fn create_loaded(
        shared: &crate::services::Services,
        count: u16,
        periods_in_transit: u16,
        first_station: StationID,
        source_xy: TileIndex,
        feeder_share: i64,
    ) -> *mut Self {
        CARGOPACKET_POOL.allocate(shared, |index| {
            native_assert!(count != 0);
            Self {
                count,
                periods_in_transit,
                feeder_share,
                source_xy: source_xy.base(),
                first_station: first_station.base(),
                ..Self::new(index)
            }
        })
    }

    /// `delete this`: the packet is dead afterwards.
    ///
    /// # Safety
    /// `this` is a live packet of the pool, in no node that is read after.
    #[expect(unsafe_code, reason = "deletes the caller's live packet")]
    pub(crate) unsafe fn delete(this: *mut Self) {
        // SAFETY: The caller's contract; a packet's `index` is its slot.
        unsafe { CARGOPACKET_POOL.delete(this) };
    }
}

/// `new CargoPacket(count, periods_in_transit, first_station, source_xy, feeder_share)`, for
/// the C++ loaders of stations and vehicles.
///
/// # Safety
/// `shared` is the live shared table.
#[expect(unsafe_code, reason = "the exported symbol and the caller's table")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_cargo_packet_new(
    shared: *const crate::services::Services,
    count: u16,
    periods_in_transit: u16,
    first_station: u16,
    source_xy: u32,
    feeder_share: i64,
) -> *mut CargoPacket {
    CargoPacket::create_loaded(
        // SAFETY: The caller's live table.
        unsafe { &*shared },
        count,
        periods_in_transit,
        StationID::from_base(first_station),
        TileIndex::from_base(source_xy),
        feeder_share,
    )
}
