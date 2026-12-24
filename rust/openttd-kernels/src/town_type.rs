/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared town-rating constants from `town_type.h`.
/// Initial rating.
pub const RATING_INITIAL: i32 = 500;
/// Rating increase for improving a town bridge.
pub const RATING_TUNNEL_BRIDGE_UP_STEP: i32 = 50;
/// Rating decrease for removing a town tunnel or bridge.
pub const RATING_TUNNEL_BRIDGE_DOWN_STEP: i32 = -250;
/// Minimum rating after removing a town tunnel or bridge.
pub const RATING_TUNNEL_BRIDGE_MINIMUM: i32 = 0;
/// `RATING_OUTSTANDING`: outstanding.
pub const RATING_OUTSTANDING: i32 = 1000;
/// Maximum town rating.
pub const RATING_MAXIMUM: i32 = RATING_OUTSTANDING;
/// Minimum town rating.
pub const RATING_MINIMUM: i32 = -1000;
/// Rating decrease for removing trees (`RATING_TREE_DOWN_STEP`).
pub const RATING_TREE_DOWN_STEP: i32 = -35;
/// Minimum rating after removing trees (`RATING_TREE_MINIMUM`).
pub const RATING_TREE_MINIMUM: i32 = RATING_MINIMUM;
/// Rating increase for planting trees (`RATING_TREE_UP_STEP`).
pub const RATING_TREE_UP_STEP: i32 = 7;
/// Maximum rating reached by planting trees (`RATING_TREE_MAXIMUM`).
pub const RATING_TREE_MAXIMUM: i32 = 220;
/// Minimum rating after removing a town house.
pub const RATING_HOUSE_MINIMUM: i32 = RATING_MINIMUM;
/// Rating increase for a successful bribe.
pub const RATING_BRIBE_UP_STEP: i32 = 200;
/// Maximum rating a bribe can reach.
pub const RATING_BRIBE_MAXIMUM: i32 = 800;
/// Rating after a failed bribe.
pub const RATING_BRIBE_DOWN_TO: i32 = -50;

/// Rating `APPALLING`.
pub const RATING_APPALLING: i32 = -400;
/// Rating `VERYPOOR`.
pub const RATING_VERYPOOR: i32 = -200;
/// Rating `POOR`.
pub const RATING_POOR: i32 = 0;
/// Rating `MEDIOCRE`.
pub const RATING_MEDIOCRE: i32 = 200;
/// Rating `GOOD`.
pub const RATING_GOOD: i32 = 400;
/// Rating `VERYGOOD`.
pub const RATING_VERYGOOD: i32 = 600;
/// Rating `EXCELLENT`.
pub const RATING_EXCELLENT: i32 = 800;
/// When a town grows, all companies have rating increased a bit ...
pub const RATING_GROWTH_UP_STEP: i32 = 5;
/// ... up to `RATING_MEDIOCRE`.
pub const RATING_GROWTH_MAXIMUM: i32 = RATING_MEDIOCRE;
/// When a town grows, company gains reputation for all well serviced stations ...
pub const RATING_STATION_UP_STEP: i32 = 12;
/// ... but loses for badly serviced stations.
pub const RATING_STATION_DOWN_STEP: i32 = -15;
/// Rating needed to remove a town tunnel or bridge, "Lenient" difficulty settings.
pub const RATING_TUNNEL_BRIDGE_NEEDED_LENIENT: i32 = 144;
/// "Neutral".
pub const RATING_TUNNEL_BRIDGE_NEEDED_NEUTRAL: i32 = 208;
/// "Hostile".
pub const RATING_TUNNEL_BRIDGE_NEEDED_HOSTILE: i32 = 400;
/// "Permissive" (local authority disabled).
pub const RATING_TUNNEL_BRIDGE_NEEDED_PERMISSIVE: i32 = RATING_MINIMUM;
/// Rating decrease for removing a roadpiece in the middle (`RATING_ROAD_DOWN_STEP_INNER`).
pub const RATING_ROAD_DOWN_STEP_INNER: i32 = -50;
/// Rating decrease for removing a roadpiece at the edge (`RATING_ROAD_DOWN_STEP_EDGE`).
pub const RATING_ROAD_DOWN_STEP_EDGE: i32 = -18;
/// Minimum rating after removing town owned road (`RATING_ROAD_MINIMUM`).
pub const RATING_ROAD_MINIMUM: i32 = -100;
/// Rating needed to remove town road, "Lenient" difficulty settings.
pub const RATING_ROAD_NEEDED_LENIENT: i32 = 16;
/// "Neutral".
pub const RATING_ROAD_NEEDED_NEUTRAL: i32 = 64;
/// "Hostile".
pub const RATING_ROAD_NEEDED_HOSTILE: i32 = 112;
/// "Permissive" (local authority disabled).
pub const RATING_ROAD_NEEDED_PERMISSIVE: i32 = RATING_MINIMUM;

/// Native `TownID`; all uint16 values remain representable.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TownID(u16);
crate::strong_typedef_type::impl_base!(TownID, u16);

/// `Town`, under the name of its former opaque handle, until #635 PR 4 renames it.
pub type TownHandle = crate::town::Town;

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (town_type.h)"
)]
impl TownID {
    /// Native `TownID::Invalid()`.
    pub const Invalid: Self = Self(u16::MAX);
}

/// Native `TownExpandMode` bit positions, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownExpandMode(u8);
#[allow(
    non_upper_case_globals,
    reason = "original town_type.h TownExpandMode enumerators"
)]
impl TownExpandMode {
    /// Allow town to place buildings.
    pub const Buildings: Self = Self(0);
    /// Allow town to place roads.
    pub const Roads: Self = Self(1);
}

/// Native `TownExpandModes`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownExpandModes(u8);
crate::strong_typedef_type::impl_base!(TownExpandModes, u8);
impl TownExpandModes {
    /// Native element-to-set conversion.
    #[must_use]
    pub const fn from_element(element: TownExpandMode) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
    /// Native set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Native `Test` of one element.
    #[must_use]
    pub const fn test(self, element: TownExpandMode) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// `BaseBitSet::None`: whether no mode is in the set.
    #[must_use]
    pub const fn none(self) -> bool {
        self.0 == 0
    }
}
crate::base_bitset_type::impl_bitset_ops!(TownExpandModes);
/// Native `TownExpandModes{a, b}` from two elements.
impl std::ops::BitOr for TownExpandMode {
    type Output = TownExpandModes;
    fn bitor(self, rhs: Self) -> TownExpandModes {
        TownExpandModes::from_element(self).with(TownExpandModes::from_element(rhs))
    }
}

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (town_type.h)"
)]
impl TownID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
}

/// The maximum length of a town name in characters including '\0'.
pub const MAX_LENGTH_TOWN_NAME_CHARS: u32 = 32;

/// Supported initial town sizes from `town_type.h`, including unnamed byte values.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TownSize(u8);
crate::enum_type::impl_underlying!(TownSize, u8);
impl TownSize {
    /// Small town.
    pub const TSZ_SMALL: Self = Self(0);
    /// Medium town.
    pub const TSZ_MEDIUM: Self = Self(1);
    /// Large town.
    pub const TSZ_LARGE: Self = Self(2);
    /// Random size, bigger than small, smaller than large.
    pub const TSZ_RANDOM: Self = Self(3);
    /// Number of available town sizes.
    pub const TSZ_END: Self = Self(4);
}

/// Town layouts from `town_type.h`; saved and loaded as an eight-bit value.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TownLayout(u8);
crate::enum_type::impl_underlying!(TownLayout, u8);
impl TownLayout {
    /// First town layout.
    pub const TL_BEGIN: Self = Self(0);
    /// Original algorithm (minimum one tile between roads).
    pub const TL_ORIGINAL: Self = Self(0);
    /// Extended original algorithm (minimum two tiles between roads).
    pub const TL_BETTER_ROADS: Self = Self(1);
    /// Geometric 2x2 grid algorithm.
    pub const TL_2X2_GRID: Self = Self(2);
    /// Geometric 3x3 grid algorithm.
    pub const TL_3X3_GRID: Self = Self(3);
    /// Random town layout.
    pub const TL_RANDOM: Self = Self(4);
    /// Number of town layouts.
    pub const NUM_TLS: Self = Self(5);
}

/// Town founding setting values; saved and loaded as an eight-bit value.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TownFounding(u8);
crate::enum_type::impl_underlying!(TownFounding, u8; from_underlying);
impl TownFounding {
    /// Used for iterations and limit testing.
    pub const TF_BEGIN: Self = Self(0);
    /// Forbidden.
    pub const TF_FORBIDDEN: Self = Self(0);
    /// Allowed.
    pub const TF_ALLOWED: Self = Self(1);
    /// Allowed, with custom town layout.
    pub const TF_CUSTOM_LAYOUT: Self = Self(2);
    /// Used for iterations and limit testing.
    pub const TF_END: Self = Self(3);
}

/// Town cargo generation modes (`town_type.h`), retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TownCargoGenMode(u8);
crate::enum_type::impl_underlying!(TownCargoGenMode, u8; from_underlying);
impl TownCargoGenMode {
    /// First cargo generation mode.
    pub const TCGM_BEGIN: Self = Self(0);
    /// Original algorithm (quadratic cargo by population).
    pub const TCGM_ORIGINAL: Self = Self(0);
    /// Bit-counted algorithm (normal distribution from individual house population).
    pub const TCGM_BITCOUNT: Self = Self(1);
    /// End of cargo generation modes.
    pub const TCGM_END: Self = Self(2);
}

/// `TransportedCargoStat<uint16_t>`: store the maximum and actually transported cargo amount for
/// the current and the last month.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransportedCargoStat {
    /// Maximum amount last month
    pub old_max: u16,
    /// Maximum amount this month
    pub new_max: u16,
    /// Actually transported last month
    pub old_act: u16,
    /// Actually transported this month
    pub new_act: u16,
}

crate::abi::layouts! {
    fn abi_layout;
    "TransportedCargoStat<uint16_t>" ["town"] => TransportedCargoStat {
        old_max,
        new_max,
        old_act,
        new_act,
    };
}
