/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `vehicle_type.h` transport identities.
/// Acceleration due to gravity: 9.8 m/s² in native units.
pub const GROUND_ACCELERATION: u32 = 9800;

/// The length of a vehicle in tile units.
pub const VEHICLE_LENGTH: u32 = 8;

/// The maximum length of a vehicle name in characters including '\0'.
pub(crate) const MAX_LENGTH_VEHICLE_NAME_CHARS: usize = 32;

/// Vehicle acceleration models, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AccelerationModel(u8);
crate::enum_type::impl_underlying!(AccelerationModel, u8; #[cfg(test)] to_underlying, from_underlying);

impl AccelerationModel {
    /// Native `AM_ORIGINAL`.
    pub const AM_ORIGINAL: Self = Self(0);
    /// Native `AM_REALISTIC`.
    pub const AM_REALISTIC: Self = Self(1);
}

/// Native `VehicleType`, including unnamed uint8 values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleType(u8);
crate::enum_type::impl_underlying!(VehicleType, u8);
crate::enum_type::impl_increment!(VehicleType, u8);

/// Native `VehicleID` with its full original integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleID(u32);
crate::strong_typedef_type::impl_base!(VehicleID, u32);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (vehicle_type.h)"
)]
impl VehicleID {
    /// Native invalid sentinel.
    pub const Invalid: Self = Self(0xFFFFF);
}

impl VehicleType {
    /// Native `VEH_BEGIN`.
    pub const VEH_BEGIN: Self = Self(0);
    /// %Train vehicle type.
    pub const VEH_TRAIN: Self = Self::VEH_BEGIN;
    /// Road vehicle type.
    pub const VEH_ROAD: Self = Self(1);
    /// %Ship vehicle type.
    pub const VEH_SHIP: Self = Self(2);
    /// %Aircraft vehicle type.
    pub const VEH_AIRCRAFT: Self = Self(3);
    /// Last company-ownable type.
    pub const VEH_COMPANY_END: Self = Self(4);
    /// Effect vehicle type (smoke, explosions, sparks, bubbles)
    pub const VEH_EFFECT: Self = Self::VEH_COMPANY_END;
    /// Disaster vehicle type.
    pub const VEH_DISASTER: Self = Self(5);
    /// Native `VEH_END`.
    pub const VEH_END: Self = Self(6);
    /// Non-existing type of vehicle.
    pub const VEH_INVALID: Self = Self(255);
}

/// Native `DepotCommandFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepotCommandFlag(u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class DepotCommandFlag` (vehicle_type.h)"
)]
impl DepotCommandFlag {
    /// The vehicle will leave the depot right after arrival (service only)
    pub const Service: Self = Self(0);
    /// Tells that it's a mass send to depot command (type in VLW flag)
    pub const MassSend: Self = Self(1);
    /// Don't cancel current goto depot command if any
    pub const DontCancel: Self = Self(2);
}

/// Native `VehicleRandomTrigger`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleRandomTrigger(u8);
crate::enum_type::impl_underlying!(VehicleRandomTrigger, u8; #[cfg(test)] to_underlying, from_underlying);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class VehicleRandomTrigger` (vehicle_type.h)"
)]
impl VehicleRandomTrigger {
    /// Affected vehicle only: Vehicle is loaded with cargo, after it was empty.
    pub const NewCargo: Self = Self(0);
    /// Front vehicle only: Consist arrived in depot.
    pub const Depot: Self = Self(1);
    /// Front vehicle only: Entire consist is empty.
    pub const Empty: Self = Self(2);
    /// All vehicles in consist: Any vehicle in the consist received new cargo.
    pub const AnyNewCargo: Self = Self(3);
    /// All vehicles in consist: 32 day callback requested rerandomisation
    pub const Callback32: Self = Self(4);
}

/// Native `DepotCommandFlags`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepotCommandFlags(u8);
crate::strong_typedef_type::impl_base!(DepotCommandFlags, u8);

impl DepotCommandFlags {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: DepotCommandFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

/// Native `VehicleRandomTriggers`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleRandomTriggers(u8);
crate::strong_typedef_type::impl_base!(VehicleRandomTriggers, u8);

impl VehicleRandomTriggers {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: VehicleRandomTrigger) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
    /// Native `EnumBitSet::Set`: set the named element.
    #[must_use]
    pub const fn set(self, element: VehicleRandomTrigger) -> Self {
        Self(crate::base_bitset_type::set_u8(self.0, element.0))
    }
    /// Native `EnumBitSet::Reset` of a set: reset every element of `other`.
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (vehicle_type.h)"
)]
impl VehicleID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(1_044_480);
}

impl DepotCommandFlags {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: DepotCommandFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl VehicleRandomTriggers {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: VehicleRandomTrigger) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

crate::base_bitset_type::impl_bitset_ops!(DepotCommandFlags);
crate::base_bitset_type::impl_bitset_ops!(VehicleRandomTriggers);
