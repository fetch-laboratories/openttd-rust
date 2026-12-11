/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared values from `road_type.h`.

/// `_roadtramtypes` (`road_type.h`): the road and tram types in order.
pub const ROADTRAMTYPES: [RoadTramType; 2] = [RoadTramType::RTT_ROAD, RoadTramType::RTT_TRAM];

/// Native `RoadTramType : bool`; true denotes the tram mask.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadTramType(pub bool);
crate::enum_type::impl_underlying!(RoadTramType, bool);

/// Native `RoadType` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadType(pub u8);
crate::enum_type::impl_underlying!(RoadType, u8);
crate::enum_type::impl_increment!(RoadType, u8);

/// Native `RoadBits` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadBits(pub u8);
crate::enum_type::impl_underlying!(RoadBits, u8);

impl RoadType {
    /// Used for iterations
    pub const ROADTYPE_BEGIN: Self = Self(0);
    /// Basic road type
    pub const ROADTYPE_ROAD: Self = Self(0);
    /// Trams
    pub const ROADTYPE_TRAM: Self = Self(1);
    /// Used for iterations
    pub const ROADTYPE_END: Self = Self(63);
    /// flag for invalid roadtype
    pub const INVALID_ROADTYPE: Self = Self(63);
}

impl RoadTramType {
    /// Road road type.
    pub const RTT_ROAD: Self = Self(false);
    /// Tram road type.
    pub const RTT_TRAM: Self = Self(true);
}

/// Native `RoadTramTypes`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadTramTypes(pub u8);
crate::enum_type::impl_underlying!(RoadTramTypes, u8);

impl RoadTramTypes {
    /// Road road type bit.
    pub const RTTB_ROAD: Self = Self(1 << RoadTramType::RTT_ROAD.0 as u8);
    /// Tram road type bit.
    pub const RTTB_TRAM: Self = Self(1 << RoadTramType::RTT_TRAM.0 as u8);
}

impl RoadBits {
    /// No road-part is build
    pub const ROAD_NONE: Self = Self(0);
    /// North-west part
    pub const ROAD_NW: Self = Self(1);
    /// South-west part
    pub const ROAD_SW: Self = Self(2);
    /// South-east part
    pub const ROAD_SE: Self = Self(4);
    /// North-east part
    pub const ROAD_NE: Self = Self(8);
    /// Full road along the x-axis (south-west + north-east)
    pub const ROAD_X: Self = Self(Self::ROAD_SW.0 | Self::ROAD_NE.0);
    /// Full road along the y-axis (north-west + south-east)
    pub const ROAD_Y: Self = Self(Self::ROAD_NW.0 | Self::ROAD_SE.0);
    /// Road at the two northern edges
    pub const ROAD_N: Self = Self(Self::ROAD_NE.0 | Self::ROAD_NW.0);
    /// Road at the two eastern edges
    pub const ROAD_E: Self = Self(Self::ROAD_NE.0 | Self::ROAD_SE.0);
    /// Road at the two southern edges
    pub const ROAD_S: Self = Self(Self::ROAD_SE.0 | Self::ROAD_SW.0);
    /// Road at the two western edges
    pub const ROAD_W: Self = Self(Self::ROAD_NW.0 | Self::ROAD_SW.0);
    /// Full 4-way crossing
    pub const ROAD_ALL: Self = Self(Self::ROAD_X.0 | Self::ROAD_Y.0);
    /// Out-of-range roadbits, used for iterations
    pub const ROAD_END: Self = Self(Self::ROAD_ALL.0 + 1);
}

/// Native `DisallowedRoadDirections`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DisallowedRoadDirections(pub u8);
crate::enum_type::impl_underlying!(DisallowedRoadDirections, u8);

impl DisallowedRoadDirections {
    /// None of the directions are disallowed
    pub const DRD_NONE: Self = Self(0);
    /// All southbound traffic is disallowed
    pub const DRD_SOUTHBOUND: Self = Self(1);
    /// All northbound traffic is disallowed
    pub const DRD_NORTHBOUND: Self = Self(2);
    /// All directions are disallowed
    pub const DRD_BOTH: Self = Self(3);
    /// Sentinel
    pub const DRD_END: Self = Self(4);
}

/// Native `RoadTypes`, retaining every underlying `u64` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadTypes(pub u64);
crate::strong_typedef_type::impl_base!(RoadTypes, u64);

impl RoadTypes {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: RoadType) -> Self {
        Self(crate::base_bitset_type::set(0, element.0))
    }
}

impl RoadTypes {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: RoadType) -> bool {
        crate::base_bitset_type::test(self.0, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Native `BaseBitSet::Set(value, set)`: set or reset `element` depending on `set`.
    #[must_use]
    pub const fn set(self, element: RoadType, set: bool) -> Self {
        if set {
            Self(crate::base_bitset_type::set(self.0, element.0))
        } else {
            Self(crate::base_bitset_type::reset(self.0, element.0))
        }
    }
    /// Native `BaseBitSet::Reset` of every element in `other`.
    #[must_use]
    pub const fn reset(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
    /// Native `BaseBitSet::Any`: test if any of the given values are set.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
    /// Native `BaseBitSet::All`: test if all of the given values are set.
    #[must_use]
    pub const fn all(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    /// Native `BaseBitSet` iteration, visiting set elements in ascending bit order.
    pub fn iter(self) -> impl Iterator<Item = RoadType> {
        let mut bits = self.0;
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let element = RoadType(crate::bitmath_func::find_first_bit(bits));
            bits &= bits - 1;
            Some(element)
        })
    }
}

/// Native `RoadTypeLabel`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadTypeLabel(pub u32);
crate::strong_typedef_type::impl_base!(RoadTypeLabel, u32);

crate::base_bitset_type::impl_bitset_ops!(RoadTypes);
crate::base_bitset_type::impl_bitset_ops!(RoadBits);
crate::base_bitset_type::impl_bitset_ops!(RoadTramTypes);
crate::base_bitset_type::impl_bitset_ops!(DisallowedRoadDirections);

impl RoadTypeLabel {
    /// Standard road label.
    pub const ROADTYPE_LABEL_ROAD: Self = Self(u32::from_be_bytes(*b"ROAD"));
    /// Tramway label.
    pub const ROADTYPE_LABEL_TRAM: Self = Self(u32::from_be_bytes(*b"ELRL"));
}
