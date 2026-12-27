/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `direction_type.h` values used by the shared helpers and ports.
//! `services.cpp` asserts every value.

/// Native `Axis`, including unnamed uint8 values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Axis(u8);
crate::enum_type::impl_underlying!(Axis, u8);

/// Native `DiagDirection` with its unchanged uint8 representation.
///
/// Native byte enums use transparent carriers: every bit pattern remains valid
/// across FFI, including source sentinels and values outside named variants.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiagDirection(u8);
crate::enum_type::impl_underlying!(DiagDirection, u8);
crate::enum_type::impl_increment!(DiagDirection, u8);

/// Native `Direction`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Direction(u8);
crate::enum_type::impl_underlying!(Direction, u8);
crate::enum_type::impl_increment!(Direction, u8; range);

impl Direction {
    /// Used to iterate
    pub const DIR_BEGIN: Self = Self(0);
    /// North
    pub const DIR_N: Self = Self(0);
    /// Northeast
    pub const DIR_NE: Self = Self(1);
    /// East
    pub const DIR_E: Self = Self(2);
    /// Southeast
    pub const DIR_SE: Self = Self(3);
    /// South
    pub const DIR_S: Self = Self(4);
    /// Southwest
    pub const DIR_SW: Self = Self(5);
    /// West
    pub const DIR_W: Self = Self(6);
    /// Northwest
    pub const DIR_NW: Self = Self(7);
    /// Used to iterate
    pub const DIR_END: Self = Self(8);
    /// Flag for an invalid direction
    pub const INVALID_DIR: Self = Self(255);
}

/// Native `DirDiff`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DirDiff(u8);
crate::enum_type::impl_underlying!(DirDiff, u8);

impl DirDiff {
    /// Both directions faces to the same direction
    pub const DIRDIFF_SAME: Self = Self(0);
    /// Angle of 45 degrees right
    pub const DIRDIFF_45RIGHT: Self = Self(1);
    /// Angle of 90 degrees right
    pub const DIRDIFF_90RIGHT: Self = Self(2);
    /// One direction is the opposite of the other one
    pub const DIRDIFF_REVERSE: Self = Self(4);
    /// Angle of 90 degrees left
    pub const DIRDIFF_90LEFT: Self = Self(6);
    /// Angle of 45 degrees left
    pub const DIRDIFF_45LEFT: Self = Self(7);
}

impl DiagDirection {
    /// Used for iterations
    pub const DIAGDIR_BEGIN: Self = Self(0);
    /// Northeast, upper right on your monitor
    pub const DIAGDIR_NE: Self = Self(0);
    /// Southeast
    pub const DIAGDIR_SE: Self = Self(1);
    /// Southwest
    pub const DIAGDIR_SW: Self = Self(2);
    /// Northwest
    pub const DIAGDIR_NW: Self = Self(3);
    /// Used for iterations
    pub const DIAGDIR_END: Self = Self(4);
    /// Flag for an invalid `DiagDirection`
    pub const INVALID_DIAGDIR: Self = Self(255);
}

/// Native `DiagDirDiff`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiagDirDiff(u8);
crate::enum_type::impl_underlying!(DiagDirDiff, u8);
crate::enum_type::impl_increment!(DiagDirDiff, u8; range);

impl DiagDirDiff {
    /// Used for iterations
    pub const DIAGDIRDIFF_BEGIN: Self = Self(0);
    /// Same directions
    pub const DIAGDIRDIFF_SAME: Self = Self(0);
    /// 90 degrees right
    pub const DIAGDIRDIFF_90RIGHT: Self = Self(1);
    /// Reverse directions
    pub const DIAGDIRDIFF_REVERSE: Self = Self(2);
    /// 90 degrees left
    pub const DIAGDIRDIFF_90LEFT: Self = Self(3);
    /// Used for iterations
    pub const DIAGDIRDIFF_END: Self = Self(4);
}

impl Axis {
    /// The X axis
    pub const AXIS_X: Self = Self(0);
    /// The y axis
    pub const AXIS_Y: Self = Self(1);
    /// Used for iterations
    pub const AXIS_END: Self = Self(2);
    /// Flag for an invalid Axis
    pub const INVALID_AXIS: Self = Self(255);
}

/// Native `Directions`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Directions(u8);

crate::base_bitset_type::impl_enum_bitset!(
    Directions, Direction, u8;
    EMPTY, from_element, test, with, without, any
);

/// Native `DiagDirections`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DiagDirections(u8);
crate::strong_typedef_type::impl_base!(DiagDirections, u8; base);

crate::base_bitset_type::impl_enum_bitset!(
    DiagDirections, DiagDirection, u8;
    EMPTY, from_element, test, with
);

impl Directions {
    /// `for (Direction dir : set)`: the set's directions in ascending order.
    pub fn iter(self) -> impl Iterator<Item = Direction> {
        crate::bitmath_func::SetBitIterator::new(u64::from(self.0)).map(Direction)
    }
}

impl Directions {
    /// All eight directions.
    pub const DIRECTIONS_ALL: Self = Self(u8::MAX);
}

crate::base_bitset_type::impl_bitset_ops!(Directions);
crate::base_bitset_type::impl_bitset_ops!(DiagDirections);
