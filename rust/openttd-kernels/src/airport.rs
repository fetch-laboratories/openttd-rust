/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `airport.h` and `airport.cpp` values and helpers. `services.cpp` asserts every value.

use crate::base_station_base::Station;
use crate::direction_type::{DirDiff, Direction};
use crate::services_assert::native_assert;
use crate::tile_type::{TILE_SIZE, TileIndex};

/* Some airport-related constants */

/// `MAX_TERMINALS`: maximum number of terminals per airport
pub const MAX_TERMINALS: u32 = 8;

/// `NUM_AIRPORTTILES_PER_GRF`: Number of airport tiles per `NewGRF`; limited to 255 to allow
/// extending Action3 with an extended byte later on.
pub const NUM_AIRPORTTILES_PER_GRF: u32 = 255;
/// `NUM_AIRPORTTILES`: Total number of airport tiles.
pub const NUM_AIRPORTTILES: u16 = 256;
/// `NEW_AIRPORTTILE_OFFSET`: offset of first newgrf airport tile
pub const NEW_AIRPORTTILE_OFFSET: u8 = 74;
/// `INVALID_AIRPORTTILE`: id for an invalid airport tile
pub const INVALID_AIRPORTTILE: u16 = NUM_AIRPORTTILES;

/// Native `AirportTypes`: Airport types. The values Rust names.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportTypes(u8);
crate::enum_type::impl_underlying!(AirportTypes, u8);
impl AirportTypes {
    /// Small airport.
    pub const AT_SMALL: Self = Self(0);
    /// Large airport.
    pub const AT_LARGE: Self = Self(1);
    /// Oilrig airport.
    pub const AT_OILRIG: Self = Self(9);
    /// Number of the first newgrf airport.
    pub const NEW_AIRPORT_OFFSET: Self = Self(10);
    /// Maximal number of airports per `NewGRF`.
    pub const NUM_AIRPORTS_PER_GRF: Self = Self(128);
    /// Maximal number of airports in total.
    pub const NUM_AIRPORTS: Self = Self(128);
    /// Invalid airport.
    pub const AT_INVALID: Self = Self(254);
    /// Dummy airport.
    pub const AT_DUMMY: Self = Self(255);
}

/// Native `AirportMovingDataFlag`: Flags for airport movement data. The values Rust names.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportMovingDataFlag(u8);
#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class AirportMovingDataFlag` (airport.h)"
)]
impl AirportMovingDataFlag {
    /// No speed restrictions.
    pub const NoSpeedClamp: Self = Self(0);
    /// Takeoff movement.
    pub const Takeoff: Self = Self(1);
    /// Turn slowly (mostly used in the air).
    pub const SlowTurn: Self = Self(2);
    /// Landing onto landing strip.
    pub const Land: Self = Self(3);
    /// Go exactly to the destination coordinates.
    pub const ExactPosition: Self = Self(4);
    /// Taxiing at the airport.
    pub const Brake: Self = Self(5);
    /// Helicopter take-off.
    pub const HeliRaise: Self = Self(6);
    /// Helicopter landing.
    pub const HeliLower: Self = Self(7);
    /// Holding pattern movement (above the airport).
    pub const Hold: Self = Self(8);
}

/// Native `AirportMovingDataFlags`: the `uint16_t` set of `AirportMovingDataFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AirportMovingDataFlags(u16);
crate::strong_typedef_type::impl_base!(AirportMovingDataFlags, u16; #[cfg(test)] from_base);
impl AirportMovingDataFlags {
    /// `Test`: whether the flag is set.
    #[must_use]
    pub const fn test(self, flag: AirportMovingDataFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, flag.0)
    }
    /// `Any`: whether any of the flags is set.
    #[must_use]
    pub fn any(self, flags: &[AirportMovingDataFlag]) -> bool {
        flags.iter().any(|&flag| self.test(flag))
    }
    /// `All`: whether all of the flags are set.
    #[must_use]
    pub fn all(self, flags: &[AirportMovingDataFlag]) -> bool {
        flags.iter().all(|&flag| self.test(flag))
    }
}

/// Native `AirportMovementStates`: Movement States on Airports (headings target). The values
/// Rust names.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportMovementStates(u8);
crate::enum_type::impl_underlying!(AirportMovementStates, u8);
impl AirportMovementStates {
    /// Go in this direction for every target.
    pub const TO_ALL: Self = Self(0);
    /// Heading for hangar.
    pub const HANGAR: Self = Self(1);
    /// Heading for terminal 1.
    pub const TERM1: Self = Self(2);
    /// Heading for terminal 2.
    pub const TERM2: Self = Self(3);
    /// Heading for terminal 3.
    pub const TERM3: Self = Self(4);
    /// Heading for terminal 4.
    pub const TERM4: Self = Self(5);
    /// Heading for terminal 5.
    pub const TERM5: Self = Self(6);
    /// Heading for terminal 6.
    pub const TERM6: Self = Self(7);
    /// Heading for helipad 1.
    pub const HELIPAD1: Self = Self(8);
    /// Heading for helipad 2.
    pub const HELIPAD2: Self = Self(9);
    /// Airplane wants to leave the airport.
    pub const TAKEOFF: Self = Self(10);
    /// Airplane has arrived at a runway for take-off.
    pub const STARTTAKEOFF: Self = Self(11);
    /// Airplane has reached end-point of the take-off runway.
    pub const ENDTAKEOFF: Self = Self(12);
    /// Helicopter wants to leave the airport.
    pub const HELITAKEOFF: Self = Self(13);
    /// Vehicle is flying in the air.
    pub const FLYING: Self = Self(14);
    /// Airplane wants to land.
    pub const LANDING: Self = Self(15);
    /// Airplane wants to finish landing.
    pub const ENDLANDING: Self = Self(16);
    /// Helicopter wants to land.
    pub const HELILANDING: Self = Self(17);
    /// Helicopter wants to finish landing.
    pub const HELIENDLANDING: Self = Self(18);
    /// Heading for terminal 7.
    pub const TERM7: Self = Self(19);
    /// Heading for terminal 8.
    pub const TERM8: Self = Self(20);
    /// Heading for helipad 3.
    pub const HELIPAD3: Self = Self(21);
    /// Aircraft is looking for a free terminal in a terminalgroup.
    pub const TERMGROUP: Self = Self(255);
}

/// Native `AirportBlock`: Movement Blocks on Airports blocks (`eg_airport_flags`). The values
/// Rust names.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportBlock(u8);
crate::enum_type::impl_underlying!(AirportBlock, u8; from_underlying);
#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class AirportBlock` (airport.h)"
)]
impl AirportBlock {
    /// Block belonging to terminal 1.
    pub const Term1: Self = Self(0);
    /// Block belonging to terminal 2.
    pub const Term2: Self = Self(1);
    /// Block belonging to terminal 3.
    pub const Term3: Self = Self(2);
    /// Block belonging to terminal 4.
    pub const Term4: Self = Self(3);
    /// Block belonging to terminal 5.
    pub const Term5: Self = Self(4);
    /// Block belonging to terminal 6.
    pub const Term6: Self = Self(5);
    /// Block belonging to helipad 1.
    pub const Helipad1: Self = Self(6);
    /// Block belonging to helipad 2.
    pub const Helipad2: Self = Self(7);
    /// `RunwayInOut`.
    pub const RunwayInOut: Self = Self(8);
    /// `RunwayIn`.
    pub const RunwayIn: Self = Self(8);
    /* blocks for new airports */
    /// Block belonging to terminal 7.
    pub const Term7: Self = Self(22);
    /// Block belonging to terminal 8.
    pub const Term8: Self = Self(23);
    /// Block belonging to helipad 3.
    pub const Helipad3: Self = Self(24);
    /// `RunwayIn2`.
    pub const RunwayIn2: Self = Self(29);
    /* end of new blocks */
    /// `Nothing`.
    pub const Nothing: Self = Self(30);
    /// Block for the zeppeliner disaster vehicle.
    pub const Zeppeliner: Self = Self(62);
    /// Dummy block for indicating a closed airport.
    pub const AirportClosed: Self = Self(63);
}

/// Native `AirportBlocks`: the `uint64_t` set of `AirportBlock`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AirportBlocks(u64);
crate::strong_typedef_type::impl_base!(AirportBlocks, u64);
impl AirportBlocks {
    /// The set holding one block.
    #[must_use]
    pub const fn from_element(block: AirportBlock) -> Self {
        Self(crate::base_bitset_type::set(0, block.0))
    }
    /// `Test`: whether the block is set.
    #[must_use]
    pub const fn test(self, block: AirportBlock) -> bool {
        crate::base_bitset_type::test(self.0, block.0)
    }
    /// `Any()`: whether any block is set.
    #[must_use]
    pub const fn is_any(self) -> bool {
        self.0 != 0
    }
    /// `Any(other)`: whether any of the other blocks is set.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
    /// `All(other)`: whether all of the other blocks are set.
    #[must_use]
    pub const fn all(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    /// `Set(other)`.
    pub const fn set(&mut self, other: Self) -> &mut Self {
        self.0 |= other.0;
        self
    }
    /// `Reset(other)`.
    pub const fn reset(&mut self, other: Self) -> &mut Self {
        self.0 &= !other.0;
        self
    }
    /// `Flip(other)`.
    pub const fn flip(&mut self, other: Self) -> &mut Self {
        self.0 ^= other.0;
        self
    }
}

/// Native `AirportMovingData`: a single location on an airport where aircraft can move to.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirportMovingData {
    /// x-coordinate of the destination.
    pub x: i16,
    /// y-coordinate of the destination.
    pub y: i16,
    /// special flags when moving towards the destination.
    pub flags: AirportMovingDataFlags,
    /// Direction to turn the aircraft after reaching the destination.
    pub direction: Direction,
}

/// Original `RotateAirportMovingData`: rotate the airport moving data to another rotation.
/// `orig` is the original moving data, `rotation` the rotation to apply and `num_tiles_x`
/// and `num_tiles_y` the size of the airport in tiles. `ChangeDir` keeps its native
/// assertion.
#[allow(
    clippy::cast_possible_truncation,
    reason = "RotateAirportMovingData stores each uint expression in the int16_t x or y"
)]
pub(crate) fn rotate_airport_moving_data(
    orig: AirportMovingData,
    rotation: Direction,
    num_tiles_x: u32,
    num_tiles_y: u32,
) -> AirportMovingData {
    let mut amd = AirportMovingData {
        x: 0,
        y: 0,
        flags: orig.flags,
        direction: crate::direction_func::change_dir(
            orig.direction,
            DirDiff::from_underlying(rotation.to_underlying()),
        ),
    };
    let size_x = num_tiles_x.wrapping_mul(TILE_SIZE);
    let size_y = num_tiles_y.wrapping_mul(TILE_SIZE);
    match rotation {
        Direction::DIR_N => {
            amd.x = orig.x;
            amd.y = orig.y;
        }
        Direction::DIR_E => {
            amd.x = orig.y;
            amd.y = size_y
                .wrapping_sub(i32::from(orig.x).cast_unsigned())
                .wrapping_sub(1) as i16;
        }
        Direction::DIR_S => {
            amd.x = size_x
                .wrapping_sub(i32::from(orig.x).cast_unsigned())
                .wrapping_sub(1) as i16;
            amd.y = size_y
                .wrapping_sub(i32::from(orig.y).cast_unsigned())
                .wrapping_sub(1) as i16;
        }
        Direction::DIR_W => {
            amd.x = size_x
                .wrapping_sub(i32::from(orig.y).cast_unsigned())
                .wrapping_sub(1) as i16;
            amd.y = orig.x;
        }
        _ => crate::services_assert::not_reached(),
    }
    amd
}

/// Native `AirportFTAClass::Flag`: Bitmask of airport flags.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportFTAClassFlag(u8);
#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class AirportFTAClass::Flag` (airport.h)"
)]
impl AirportFTAClassFlag {
    /// Can planes land on this airport type?
    pub const Airplanes: Self = Self(0);
    /// Can helicopters land on this airport type?
    pub const Helicopters: Self = Self(1);
    /// This airport has a short landing strip, dangerous for fast aircraft.
    pub const ShortStrip: Self = Self(2);
}

/// Native `AirportFTAClass::Flags`: the `uint8_t` set of `AirportFTAClass::Flag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportFTAClassFlags(u8);
crate::strong_typedef_type::impl_base!(AirportFTAClassFlags, u8; from_base);
impl AirportFTAClassFlags {
    /// Native `EnumBitSet::Test`: is the named flag set?
    #[must_use]
    pub fn test(self, element: AirportFTAClassFlag) -> bool {
        crate::bitmath_func::has_bit(self.0, element.0)
    }
}

/// Original `GetAirport`: get the finite state machine of an airport type, preserving the
/// distinct dummy finite-state machine.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn get_airport(
    airport_type: u8,
    s: &crate::newgrf_airport::Services,
) -> *const std::ffi::c_void {
    if airport_type == AirportTypes::AT_DUMMY.to_underlying() {
        s.dummy_fta
    } else {
        // SAFETY: A slot of the static array; a field-sized load.
        unsafe { (*crate::newgrf_airport::AirportSpec::get(airport_type)).fsm }
    }
}

/// Original `GetVehiclePosOnBuild`: the position (index in airport node array) where an
/// aircraft built on `hangar_tile` ends up. The hangar operation consumes the selected spec
/// directly, keeping its native scan and rotation.
#[expect(unsafe_code, reason = "reads the airport's spec in place")]
pub(crate) fn get_vehicle_pos_on_build(
    hangar_tile: TileIndex,
    s: &crate::newgrf_airport::Services,
) -> u8 {
    let st = Station::get_by_tile(&crate::map_func::World::new(s.shared()), hangar_tile);
    let (airport, spec) = crate::station_base::AirportHangars::of_station(st, s);
    // SAFETY: A slot of the static array or the dummy constant, which no call below changes.
    let r#as = unsafe { &*spec };
    let apc = r#as.fsm;
    /* When we click on hangar we know the tile it is on. By that we know
     * its position in the array of depots the airport has.....we can search
     * layout for #th position of depot. Since layout must start with a listing
     * of all depots, it is simple */
    let mut i = 0_u32;
    loop {
        if airport.get_hangar_tile(i, r#as) == hangar_tile {
            native_assert!(
                (s.fta_heading)(apc, i) == AirportMovementStates::HANGAR.to_underlying()
            );
            return (s.fta_position)(apc, i);
        }
        i = i.wrapping_add(1);
    }
}
