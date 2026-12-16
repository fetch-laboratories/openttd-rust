/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `base_consist.h` values shared by simulation owners.

/// Native `VehicleFlag`: Bit numbers in `Vehicle::vehicle_flags`. The values Rust names.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleFlag(u8);
crate::enum_type::impl_underlying!(VehicleFlag, u8; #[cfg(test)] to_underlying);
#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class VehicleFlag` (base_consist.h)"
)]
impl VehicleFlag {
    /// Vehicle has finished loading.
    pub const LoadingFinished: Self = Self(0);
    /// Vehicle is unloading cargo.
    pub const CargoUnloading: Self = Self(1);
    /// Vehicle is a prototype (accepted as exclusive preview).
    pub const BuiltAsPrototype: Self = Self(2);
    /// Whether the vehicle has started running on the timetable yet.
    pub const TimetableStarted: Self = Self(3);
    /// Whether the vehicle should fill in the timetable automatically.
    pub const AutofillTimetable: Self = Self(4);
    /// Whether non-destructive auto-fill should preserve waiting times.
    pub const AutofillPreserveWaitTime: Self = Self(5);
    /// Don't load anymore during the next load cycle.
    pub const StopLoading: Self = Self(6);
    /// Service interval is custom.
    pub const ServiceIntervalIsCustom: Self = Self(8);
    /// Service interval is percent.
    pub const ServiceIntervalIsPercent: Self = Self(9);
}

/// Native `VehicleFlags`: the set of `VehicleFlag`s over `uint16_t`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VehicleFlags(u16);
crate::strong_typedef_type::impl_base!(VehicleFlags, u16);
impl VehicleFlags {
    /// `EnumBitSet::Test`: whether `element` is in the set.
    pub const fn test(self, element: VehicleFlag) -> bool {
        self.0 & (1 << element.0) != 0
    }
    /// `EnumBitSet::Set`: the set with `element` added.
    #[must_use]
    pub const fn set(self, element: VehicleFlag) -> Self {
        Self(self.0 | (1 << element.0))
    }
    /// `EnumBitSet::Reset`: the set with `element` removed.
    #[must_use]
    pub const fn reset(self, element: VehicleFlag) -> Self {
        Self(self.0 & !(1 << element.0))
    }
    /// `EnumBitSet::Flip`: the set with `element` toggled.
    #[must_use]
    pub const fn flip(self, element: VehicleFlag) -> Self {
        Self(self.0 ^ (1 << element.0))
    }
}
