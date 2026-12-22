/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `station_type.h` constants, asserted by native compilation.
/// Native `MAX_LENGTH_STATION_NAME_CHARS`.
pub const MAX_LENGTH_STATION_NAME_CHARS: usize = 32;

/// Opaque native `BaseStation`; valid only while its native pool shell lives.
#[repr(C)]
pub struct BaseStation {
    _private: [u8; 0],
}

/// Native `StationID` with its full original integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationID(u16);
crate::strong_typedef_type::impl_base!(StationID, u16);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (station_type.h)"
)]
impl StationID {
    /// Native invalid sentinel.
    pub const Invalid: Self = Self(u16::MAX);
}

impl StationID {
    /// Native `NEW_STATION`.
    pub const NEW_STATION: Self = Self(0xFFFD);
}

/// Opaque native `Station`, distinct from its station/waypoint pool base.
#[repr(C)]
pub struct Station {
    _private: [u8; 0],
}

/// `MAX_CATCHMENT`: maximum catchment for airports with "modified catchment" enabled.
///
/// The pin's `uint`, held as `u8` for the `uint8_t` airport catchment it clamps; the station scan
/// widens it to the `uint` by which it expands its search area.
pub const MAX_CATCHMENT: u8 = 10;
/// `CA_NONE`: catchment without facilities.
pub const CA_NONE: u32 = 0;
/// `CA_BUS`, with modified catchment.
pub const CA_BUS: u32 = 3;
/// `CA_TRUCK`, with modified catchment.
pub const CA_TRUCK: u32 = 3;
/// `CA_TRAIN`, with modified catchment.
pub const CA_TRAIN: u32 = 4;
/// `CA_DOCK`, with modified catchment.
pub const CA_DOCK: u32 = 5;
/// `CA_UNMODIFIED`: every facility without modified catchment.
pub const CA_UNMODIFIED: u32 = 4;

/// Native station tile kind (uint8).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationType(u8);
crate::enum_type::impl_underlying!(StationType, u8);

/// Native `RoadStopType : uint8_t` (bus 0, truck 1).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadStopType(u8);
crate::enum_type::impl_underlying!(RoadStopType, u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class StationType` (station_type.h)"
)]
impl StationType {
    /// Native `Rail`.
    pub const Rail: Self = Self(0);
    /// Native `Airport`.
    pub const Airport: Self = Self(1);
    /// Native `Truck`.
    pub const Truck: Self = Self(2);
    /// Native `Bus`.
    pub const Bus: Self = Self(3);
    /// Native `Oilrig`.
    pub const Oilrig: Self = Self(4);
    /// Native `Dock`.
    pub const Dock: Self = Self(5);
    /// Native `Buoy`.
    pub const Buoy: Self = Self(6);
    /// Native `RailWaypoint`.
    pub const RailWaypoint: Self = Self(7);
    /// Native `RoadWaypoint`.
    pub const RoadWaypoint: Self = Self(8);
    /// Native `End`.
    pub const End: Self = Self(9);
}

/// Native `StationFacility`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationFacility(u8);
crate::enum_type::impl_underlying!(StationFacility, u8; #[cfg(test)] to_underlying);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class StationFacility` (station_type.h)"
)]
impl StationFacility {
    /// Station with train station
    pub const Train: Self = Self(0);
    /// Station with truck stops
    pub const TruckStop: Self = Self(1);
    /// Station with bus stops
    pub const BusStop: Self = Self(2);
    /// Station with an airport
    pub const Airport: Self = Self(3);
    /// Station with a dock
    pub const Dock: Self = Self(4);
    /// Station is a waypoint
    pub const Waypoint: Self = Self(7);
}

/// Native `StationHadVehicleOfType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationHadVehicleOfType(u8);
crate::enum_type::impl_underlying!(StationHadVehicleOfType, u8);

impl StationHadVehicleOfType {
    /// Station has seen no vehicles
    pub const HVOT_NONE: Self = Self(0);
    /// Station has seen a train
    pub const HVOT_TRAIN: Self = Self(2);
    /// Station has seen a bus
    pub const HVOT_BUS: Self = Self(4);
    /// Station has seen a truck
    pub const HVOT_TRUCK: Self = Self(8);
    /// Station has seen an aircraft
    pub const HVOT_AIRCRAFT: Self = Self(16);
    /// Station has seen a ship
    pub const HVOT_SHIP: Self = Self(32);
    /// Station is a waypoint (`NewGRF` only!)
    pub const HVOT_WAYPOINT: Self = Self(64);
}

/// Native `StationRandomTrigger`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationRandomTrigger(u8);
crate::enum_type::impl_underlying!(StationRandomTrigger, u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class StationRandomTrigger` (station_type.h)"
)]
impl StationRandomTrigger {
    /// Trigger station on new cargo arrival.
    pub const NewCargo: Self = Self(0);
    /// Trigger station when cargo is completely taken.
    pub const CargoTaken: Self = Self(1);
    /// Trigger platform when train arrives.
    pub const VehicleArrives: Self = Self(2);
    /// Trigger platform when train leaves.
    pub const VehicleDeparts: Self = Self(3);
    /// Trigger platform when train loads/unloads.
    pub const VehicleLoads: Self = Self(4);
    /// Trigger platform when train reserves path.
    pub const PathReservation: Self = Self(5);
}

/// Native `StationAnimationTrigger`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationAnimationTrigger(u8);
crate::enum_type::impl_underlying!(StationAnimationTrigger, u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class StationAnimationTrigger` (station_type.h)"
)]
impl StationAnimationTrigger {
    /// Trigger tile when built.
    pub const Built: Self = Self(0);
    /// Trigger station on new cargo arrival.
    pub const NewCargo: Self = Self(1);
    /// Trigger station when cargo is completely taken.
    pub const CargoTaken: Self = Self(2);
    /// Trigger platform when train arrives.
    pub const VehicleArrives: Self = Self(3);
    /// Trigger platform when train leaves.
    pub const VehicleDeparts: Self = Self(4);
    /// Trigger platform when train loads/unloads.
    pub const VehicleLoads: Self = Self(5);
    /// Trigger station every 250 ticks.
    pub const AcceptanceTick: Self = Self(6);
    /// Trigger in the periodic tile loop.
    pub const TileLoop: Self = Self(7);
    /// Trigger platform when train reserves path.
    pub const PathReservation: Self = Self(8);
    /// Native `End`.
    pub const End: Self = Self(9);
}

/// Native `AirportAnimationTrigger`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportAnimationTrigger(u8);
crate::enum_type::impl_underlying!(AirportAnimationTrigger, u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class AirportAnimationTrigger` (station_type.h)"
)]
impl AirportAnimationTrigger {
    /// Triggered when the airport is built (for all tiles at the same time).
    pub const Built: Self = Self(0);
    /// Triggered in the periodic tile loop.
    pub const TileLoop: Self = Self(1);
    /// Triggered when new cargo arrives at the station (for all tiles at the same time).
    pub const NewCargo: Self = Self(2);
    /// Triggered when a cargo type is completely removed from the station (for all tiles at the same time).
    pub const CargoTaken: Self = Self(3);
    /// Triggered every 250 ticks (for all tiles at the same time).
    pub const AcceptanceTick: Self = Self(4);
    /// Triggered when an airplane (not a helicopter) touches down at the airport (for single tile).
    pub const AirplaneTouchdown: Self = Self(5);
}

/// Native `StationFacilities`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationFacilities(u8);
crate::strong_typedef_type::impl_base!(StationFacilities, u8);

impl StationFacilities {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: StationFacility) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
    /// `BaseBitSet::Count`: the number of facilities in the set.
    #[must_use]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }
}

/// Native `StationRandomTriggers`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationRandomTriggers(u8);
crate::strong_typedef_type::impl_base!(StationRandomTriggers, u8);

impl StationRandomTriggers {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: StationRandomTrigger) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

/// Native `StationAnimationTriggers`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StationAnimationTriggers(u16);
crate::strong_typedef_type::impl_base!(StationAnimationTriggers, u16);

impl StationAnimationTriggers {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: StationAnimationTrigger) -> Self {
        Self(crate::base_bitset_type::set_u16(0, element.0))
    }
}

/// Native `AirportAnimationTriggers`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AirportAnimationTriggers(u8);
crate::strong_typedef_type::impl_base!(AirportAnimationTriggers, u8; from_base);

impl AirportAnimationTriggers {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: AirportAnimationTrigger) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

/// Native `RoadStopID`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadStopID(u16);
crate::strong_typedef_type::impl_base!(RoadStopID, u16);

impl crate::pool::PoolId for RoadStopID {
    fn index(self) -> usize {
        usize::from(self.base())
    }
}

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (station_type.h)"
)]
impl RoadStopID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(65535);
}

impl StationID {
    /// Join an adjacent station.
    pub const ADJACENT_STATION: Self = Self(0xFFFE);
}

impl StationFacilities {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: StationFacility) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Native `BaseBitSet::Any(other)`: whether any of the given elements are set.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

impl StationRandomTriggers {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: StationRandomTrigger) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Native `BaseBitSet::Set(element)`.
    pub const fn set(&mut self, element: StationRandomTrigger) {
        self.0 = crate::base_bitset_type::set_u8(self.0, element.0);
    }
    /// Native `BaseBitSet::Reset(other)`: clear every element of `other`.
    pub const fn reset(&mut self, other: Self) {
        self.0 &= !other.0;
    }
}

impl StationAnimationTriggers {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: StationAnimationTrigger) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl AirportAnimationTriggers {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: AirportAnimationTrigger) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl StationFacility {
    /// Fake facility for display of recently removed station signs.
    pub const STATION_FACILITY_GHOST: Self = Self(6);
}

crate::base_bitset_type::impl_bitset_ops!(StationFacilities);
crate::base_bitset_type::impl_bitset_ops!(StationRandomTriggers);
crate::base_bitset_type::impl_bitset_ops!(StationAnimationTriggers);
crate::base_bitset_type::impl_bitset_ops!(AirportAnimationTriggers);
crate::base_bitset_type::impl_bitset_ops!(StationHadVehicleOfType);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class RoadStopType` (station_type.h)"
)]
impl RoadStopType {
    /// A standard stop for buses.
    pub const Bus: Self = Self(0);
    /// A standard stop for trucks.
    pub const Truck: Self = Self(1);
    /// End of valid types.
    pub const End: Self = Self(2);
}

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (station_type.h)"
)]
impl StationID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
}
