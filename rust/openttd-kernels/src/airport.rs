/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `airport.h` and `airport.cpp` values and helpers. `services.cpp` asserts every value.

use crate::base_station_base::Station;
use crate::direction_type::{DiagDirection, DirDiff, Direction};
use crate::services_assert::native_assert;
use crate::table::airport_movement::{
    AIRPORT_ENTRIES_CITY, AIRPORT_ENTRIES_COMMUTER, AIRPORT_ENTRIES_COUNTRY, AIRPORT_ENTRIES_DUMMY,
    AIRPORT_ENTRIES_HELIDEPOT, AIRPORT_ENTRIES_HELIPORT, AIRPORT_ENTRIES_HELISTATION,
    AIRPORT_ENTRIES_INTERCONTINENTAL, AIRPORT_ENTRIES_INTERNATIONAL, AIRPORT_ENTRIES_METROPOLITAN,
    AIRPORT_ENTRIES_OILRIG, AIRPORT_FTA_CITY, AIRPORT_FTA_COMMUTER, AIRPORT_FTA_COUNTRY,
    AIRPORT_FTA_DUMMY, AIRPORT_FTA_HELIDEPOT, AIRPORT_FTA_HELIPORT, AIRPORT_FTA_HELISTATION,
    AIRPORT_FTA_INTERCONTINENTAL, AIRPORT_FTA_INTERNATIONAL, AIRPORT_FTA_METROPOLITAN,
    AIRPORT_FTA_OILRIG, AIRPORT_MOVING_DATA_CITY, AIRPORT_MOVING_DATA_COMMUTER,
    AIRPORT_MOVING_DATA_COUNTRY, AIRPORT_MOVING_DATA_DUMMY, AIRPORT_MOVING_DATA_HELIDEPOT,
    AIRPORT_MOVING_DATA_HELIPORT, AIRPORT_MOVING_DATA_HELISTATION,
    AIRPORT_MOVING_DATA_INTERCONTINENTAL, AIRPORT_MOVING_DATA_INTERNATIONAL,
    AIRPORT_MOVING_DATA_METROPOLITAN, AIRPORT_MOVING_DATA_OILRIG, AIRPORT_TERMINAL_CITY,
    AIRPORT_TERMINAL_COMMUTER, AIRPORT_TERMINAL_COUNTRY, AIRPORT_TERMINAL_INTERCONTINENTAL,
    AIRPORT_TERMINAL_INTERNATIONAL, AIRPORT_TERMINAL_METROPOLITAN,
};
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
crate::strong_typedef_type::impl_base!(AirportMovingDataFlags, u16; #[cfg(test)] base, #[cfg(test)] from_base);
crate::base_bitset_type::impl_enum_bitset!(
    AirportMovingDataFlags, AirportMovingDataFlag, u16;
    EMPTY, from_element, with, test
);
impl AirportMovingDataFlags {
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
    /// `AirportBusy`.
    pub const AirportBusy: Self = Self(8);
    /// `RunwayOut`.
    pub const RunwayOut: Self = Self(9);
    /// `TaxiwayBusy`.
    pub const TaxiwayBusy: Self = Self(10);
    /// `OutWay`.
    pub const OutWay: Self = Self(11);
    /// `InWay`.
    pub const InWay: Self = Self(12);
    /// `AirportEntrance`.
    pub const AirportEntrance: Self = Self(13);
    /// `TermGroup1`.
    pub const TermGroup1: Self = Self(14);
    /// `TermGroup2`.
    pub const TermGroup2: Self = Self(15);
    /// `Hangar2Area`.
    pub const Hangar2Area: Self = Self(16);
    /// `TermGroup2Enter1`.
    pub const TermGroup2Enter1: Self = Self(17);
    /// `TermGroup2Enter2`.
    pub const TermGroup2Enter2: Self = Self(18);
    /// `TermGroup2Exit1`.
    pub const TermGroup2Exit1: Self = Self(19);
    /// `TermGroup2Exit2`.
    pub const TermGroup2Exit2: Self = Self(20);
    /// `PreHelipad`.
    pub const PreHelipad: Self = Self(21);
    /* blocks for new airports */
    /// Block belonging to terminal 7.
    pub const Term7: Self = Self(22);
    /// Block belonging to terminal 8.
    pub const Term8: Self = Self(23);
    /// Block belonging to helipad 3.
    pub const Helipad3: Self = Self(24);
    /// `Hangar1Area`.
    pub const Hangar1Area: Self = Self(26);
    /// `OutWay2`.
    pub const OutWay2: Self = Self(27);
    /// `InWay2`.
    pub const InWay2: Self = Self(28);
    /// `RunwayIn2`.
    pub const RunwayIn2: Self = Self(29);
    /// `RunwayOut2`: re-uses [`Self::TaxiwayBusy`].
    pub const RunwayOut2: Self = Self(10);
    /// `HelipadGroup`: re-uses [`Self::AirportEntrance`].
    pub const HelipadGroup: Self = Self(13);
    /// `OutWay3`.
    pub const OutWay3: Self = Self(31);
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
crate::base_bitset_type::impl_enum_bitset!(
    AirportBlocks, AirportBlock, u64;
    EMPTY, from_element, with, test, any, all, is_any
);
impl AirportBlocks {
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
crate::strong_typedef_type::impl_base!(AirportFTAClassFlags, u8; #[cfg(test)] base);
crate::base_bitset_type::impl_enum_bitset!(
    AirportFTAClassFlags, AirportFTAClassFlag, u8;
    from_element, with, test
);

/// Native `AirportFTA`: internal structure used in openttd - Finite sTate mAchine --> FTA.
/// Its `next` is the rest of its position's choices ([`AirportFTANode::next`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirportFTA {
    /// bitmap of blocks that could be reserved
    pub blocks: AirportBlocks,
    /// the position that an airplane is at
    pub position: u8,
    /// next position from this position
    pub next_position: u8,
    /// heading (current orders), guiding an airplane to its target on an airport
    pub heading: u8,
}

/// A `const AirportFTA *` into a machine: one choice of a position, with the choices after it.
/// Two nodes are equal when they are the same choice, as the original's pointers are.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AirportFTANode(&'static [AirportFTA]);
impl AirportFTANode {
    /// `AirportFTA::next`: possible extra movement choices from this position
    pub(crate) fn next(self) -> Option<Self> {
        let next = &self.0[1..];
        (!next.is_empty()).then_some(Self(next))
    }
}
impl std::ops::Deref for AirportFTANode {
    type Target = AirportFTA;
    fn deref(&self) -> &AirportFTA {
        &self.0[0]
    }
}
impl PartialEq for AirportFTANode {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0.as_ptr(), other.0.as_ptr())
    }
}

/// Native `AirportFTAClass`: Finite sTate mAchine (FTA) of an airport. Every machine is a
/// constant, in the form `AirportBuildAutomata` gave it at startup.
#[derive(Debug)]
pub struct AirportFTAClass {
    /// Movement data.
    pub moving_data: &'static [AirportMovingData],
    /// state machine for airport: the choices of each position, in the order of the original's
    /// linked list
    pub layout: &'static [&'static [AirportFTA]],
    /// Array with the number of terminal groups, followed by the number of terminals in each
    /// group. Empty where the original has a null pointer.
    pub terminals: &'static [u8],
    /// Number of helipads on this airport. When 0 helicopters will go to normal terminals.
    pub num_helipads: u8,
    /// Flags for this airport type.
    pub flags: AirportFTAClassFlags,
    /// when an airplane arrives at this airport, enter it at position `entry_point`, index
    /// depends on direction
    pub entry_points: [u8; DiagDirection::DIAGDIR_END.to_underlying() as usize],
    /// Z adjustment for helicopter pads
    pub delta_z: u8,
}
impl AirportFTAClass {
    /// `nofelements`: number of positions the airport consists of
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's uint8_t nofelements, which is below MAX_ELEMENTS (255)"
    )]
    pub(crate) const fn nofelements(&self) -> u8 {
        self.layout.len() as u8
    }

    /// `MovingData`: get movement data at a position.
    /// @param position Element number to get movement data about.
    /// @return Pointer to the movement data.
    pub(crate) fn moving_data(&self, position: u8) -> AirportMovingData {
        native_assert!(position < self.nofelements());
        self.moving_data[usize::from(position)]
    }

    /// `&layout[position]`.
    pub(crate) fn layout(&self, position: u8) -> AirportFTANode {
        AirportFTANode(self.layout[usize::from(position)])
    }
}

/// `AIRPORT`: define an airport.
/// @param `num_helipads` Number of heli pads.
/// @param `short_strip` Airport has a short land/take-off strip.
const fn airport(
    moving_data: &'static [AirportMovingData],
    terminals: &'static [u8],
    entry_points: [u8; 4],
    layout: &'static [&'static [AirportFTA]],
    num_helipads: u8,
    short_strip: bool,
) -> AirportFTAClass {
    let flags = AirportFTAClassFlags::from_element(AirportFTAClassFlag::Airplanes).with(
        AirportFTAClassFlags::from_element(AirportFTAClassFlag::Helicopters),
    );
    AirportFTAClass {
        moving_data,
        layout,
        terminals,
        num_helipads,
        flags: if short_strip {
            flags.with(AirportFTAClassFlags::from_element(
                AirportFTAClassFlag::ShortStrip,
            ))
        } else {
            flags
        },
        entry_points,
        delta_z: 0,
    }
}

/// `HELIPORT`: define a heliport.
/// @param `num_helipads` Number of heli pads.
/// @param `delta_z` Height of the airport above the land.
const fn heliport(
    moving_data: &'static [AirportMovingData],
    entry_points: [u8; 4],
    layout: &'static [&'static [AirportFTA]],
    num_helipads: u8,
    delta_z: u8,
) -> AirportFTAClass {
    AirportFTAClass {
        moving_data,
        layout,
        terminals: &[],
        num_helipads,
        flags: AirportFTAClassFlags::from_element(AirportFTAClassFlag::Helicopters),
        entry_points,
        delta_z,
    }
}

/// `_airportfta_country`.
pub(crate) static AIRPORTFTA_COUNTRY: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_COUNTRY,
    AIRPORT_TERMINAL_COUNTRY,
    AIRPORT_ENTRIES_COUNTRY,
    AIRPORT_FTA_COUNTRY,
    0,
    true,
);
/// `_airportfta_city`.
pub(crate) static AIRPORTFTA_CITY: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_CITY,
    AIRPORT_TERMINAL_CITY,
    AIRPORT_ENTRIES_CITY,
    AIRPORT_FTA_CITY,
    0,
    false,
);
/// `_airportfta_heliport`.
pub(crate) static AIRPORTFTA_HELIPORT: AirportFTAClass = heliport(
    AIRPORT_MOVING_DATA_HELIPORT,
    AIRPORT_ENTRIES_HELIPORT,
    AIRPORT_FTA_HELIPORT,
    1,
    60,
);
/// `_airportfta_metropolitan`.
pub(crate) static AIRPORTFTA_METROPOLITAN: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_METROPOLITAN,
    AIRPORT_TERMINAL_METROPOLITAN,
    AIRPORT_ENTRIES_METROPOLITAN,
    AIRPORT_FTA_METROPOLITAN,
    0,
    false,
);
/// `_airportfta_international`.
pub(crate) static AIRPORTFTA_INTERNATIONAL: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_INTERNATIONAL,
    AIRPORT_TERMINAL_INTERNATIONAL,
    AIRPORT_ENTRIES_INTERNATIONAL,
    AIRPORT_FTA_INTERNATIONAL,
    2,
    false,
);
/// `_airportfta_commuter`.
pub(crate) static AIRPORTFTA_COMMUTER: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_COMMUTER,
    AIRPORT_TERMINAL_COMMUTER,
    AIRPORT_ENTRIES_COMMUTER,
    AIRPORT_FTA_COMMUTER,
    2,
    true,
);
/// `_airportfta_helidepot`.
pub(crate) static AIRPORTFTA_HELIDEPOT: AirportFTAClass = heliport(
    AIRPORT_MOVING_DATA_HELIDEPOT,
    AIRPORT_ENTRIES_HELIDEPOT,
    AIRPORT_FTA_HELIDEPOT,
    1,
    0,
);
/// `_airportfta_intercontinental`.
pub(crate) static AIRPORTFTA_INTERCONTINENTAL: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_INTERCONTINENTAL,
    AIRPORT_TERMINAL_INTERCONTINENTAL,
    AIRPORT_ENTRIES_INTERCONTINENTAL,
    AIRPORT_FTA_INTERCONTINENTAL,
    2,
    false,
);
/// `_airportfta_helistation`.
pub(crate) static AIRPORTFTA_HELISTATION: AirportFTAClass = heliport(
    AIRPORT_MOVING_DATA_HELISTATION,
    AIRPORT_ENTRIES_HELISTATION,
    AIRPORT_FTA_HELISTATION,
    3,
    0,
);
/// `_airportfta_oilrig`.
pub(crate) static AIRPORTFTA_OILRIG: AirportFTAClass = heliport(
    AIRPORT_MOVING_DATA_OILRIG,
    AIRPORT_ENTRIES_OILRIG,
    AIRPORT_FTA_OILRIG,
    1,
    54,
);
/// `_airportfta_dummy`.
pub(crate) static AIRPORTFTA_DUMMY: AirportFTAClass = airport(
    AIRPORT_MOVING_DATA_DUMMY,
    &[],
    AIRPORT_ENTRIES_DUMMY,
    AIRPORT_FTA_DUMMY,
    0,
    false,
);

/// Original `GetAirport`: get the finite state machine of an airport type, preserving the
/// distinct dummy finite-state machine.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn get_airport(airport_type: u8) -> Option<&'static AirportFTAClass> {
    if airport_type == AirportTypes::AT_DUMMY.to_underlying() {
        Some(&AIRPORTFTA_DUMMY)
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
            let node = apc.expect("an airport has a state machine").layout[i as usize][0];
            native_assert!(node.heading == AirportMovementStates::HANGAR.to_underlying());
            return node.position;
        }
        i = i.wrapping_add(1);
    }
}
