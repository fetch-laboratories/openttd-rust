/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `linkgraph_type.h` values. `services.cpp` asserts every value.

/// `LinkGraphID`, retaining the native u16 coordinate and reuse semantics.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkGraphID(u16);
crate::strong_typedef_type::impl_base!(LinkGraphID, u16);
crate::pool::pool_id!(LinkGraphID);

/// `LinkGraphJobID`, with the source u16 index/end/null representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkGraphJobID(u16);
crate::strong_typedef_type::impl_base!(LinkGraphJobID, u16);

/// `EdgeUpdateModes`, the `EnumBitSet<EdgeUpdateMode, uint8_t>` base value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeUpdateModes(u8);
crate::strong_typedef_type::impl_base!(EdgeUpdateModes, u8; from_base);
crate::base_bitset_type::impl_enum_bitset!(
    EdgeUpdateModes, EdgeUpdateMode, u8;
    EMPTY, from_element, test, with
);

impl LinkGraphID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(65535);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(65535);
}

impl LinkGraphJobID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(65535);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(65535);
}

/// Special link-update modes from `linkgraph_type.h`.
///
/// Restricted links are served by vehicles with no-loading orders: cargo may
/// arrive in those vehicles, but may not be generated or transferred at the
/// source station. Separate restricted and unrestricted timestamps track when
/// either service expires, making a link fully restricted or unrestricted.
/// Refresh keeps a minimum capacity; Increase adds the supplied capacity.
/// Every underlying byte remains representable.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeUpdateMode(u8);

impl EdgeUpdateMode {
    /// Increase capacity.
    pub const Increase: Self = Self(0);
    /// Refresh capacity.
    pub const Refresh: Self = Self(1);
    /// Use restricted link.
    pub const Restricted: Self = Self(2);
    /// Use unrestricted link.
    pub const Unrestricted: Self = Self(3);
}

/// `DistributionType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DistributionType(u8);
crate::enum_type::impl_underlying!(DistributionType, u8; to_underlying);
impl DistributionType {
    /// The first type.
    pub const DT_BEGIN: Self = Self(0);
    /// The least type.
    pub const DT_MIN: Self = Self(0);
    /// Manual distribution. No link graph calculations are run.
    pub const DT_MANUAL: Self = Self(0);
    /// Asymmetric distribution. Usually cargo will only travel in one direction.
    pub const DT_ASYMMETRIC: Self = Self(1);
    /// Maximum non-symmetric distribution.
    pub const DT_MAX_NONSYMMETRIC: Self = Self(1);
    /// The greatest type.
    pub const DT_MAX: Self = Self(2);
    /// Symmetric distribution. The same amount of cargo travels in each direction between each
    /// pair of nodes.
    pub const DT_SYMMETRIC: Self = Self(2);
}

/// Native `NodeID`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeID(u16);
crate::strong_typedef_type::impl_base!(NodeID, u16);

impl NodeID {
    /// Native invalid node sentinel.
    pub const INVALID_NODE: Self = Self(u16::MAX);
}
