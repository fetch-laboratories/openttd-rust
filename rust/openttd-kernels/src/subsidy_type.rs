/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Named cache flags from `subsidy_type.h`.
/// Native `PartOfSubsidy`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartOfSubsidy(u8);

impl PartOfSubsidy {
    /// town/industry is source of subsidised path
    pub const Source: Self = Self(0);
    /// town/industry is destination of subsidised path
    pub const Destination: Self = Self(1);
}

/// Native `PartsOfSubsidy`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartsOfSubsidy(u8);

crate::base_bitset_type::impl_enum_bitset!(
    PartsOfSubsidy, PartOfSubsidy, u8;
    EMPTY, from_element, test, with
);

crate::base_bitset_type::impl_bitset_ops!(PartsOfSubsidy);

/// Native `SubsidyID`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SubsidyID(u16);
crate::strong_typedef_type::impl_base!(SubsidyID, u16);

impl SubsidyID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(256);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(65535);
}
