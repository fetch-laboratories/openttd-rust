/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `slope_type.h`.

/// Slope corners use N/E/S/W, with north at the top of the tile. Four corner
/// bits and one steep bit describe a continuous slope. Halftile slopes use
/// another flag and two corner bits for the leveled side. Only one side of a
/// steep slope can be leveled: halftile slopes span only one height level.
/// Every underlying byte remains representable.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slope(pub u8);
crate::enum_type::impl_underlying!(Slope, u8);

/// Native `Foundation` representation; every byte pattern is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Foundation(pub u8);
crate::enum_type::impl_underlying!(Foundation, u8);

/// `VALID_LEVEL_CROSSING_SLOPES`: constant bitset with safe slopes for building a level
/// crossing. Each term is the original's `M(x)`, `1U << (x)` (`slope_type.h:84`), a bit the
/// original writes by hand rather than through a `BaseBitSet`.
pub const VALID_LEVEL_CROSSING_SLOPES: u32 = (1 << Slope::SLOPE_SEN.0)
    | (1 << Slope::SLOPE_ENW.0)
    | (1 << Slope::SLOPE_NWS.0)
    | (1 << Slope::SLOPE_NS.0)
    | (1 << Slope::SLOPE_WSE.0)
    | (1 << Slope::SLOPE_EW.0)
    | (1 << Slope::SLOPE_FLAT.0);

/// Native `Corner`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Corner(pub u8);
crate::enum_type::impl_underlying!(Corner, u8);

impl Corner {
    /// Native `CORNER_W`.
    pub const CORNER_W: Self = Self(0);
    /// Native `CORNER_S`.
    pub const CORNER_S: Self = Self(1);
    /// Native `CORNER_E`.
    pub const CORNER_E: Self = Self(2);
    /// Native `CORNER_N`.
    pub const CORNER_N: Self = Self(3);
    /// Native `CORNER_END`.
    pub const CORNER_END: Self = Self(4);
    /// Native `CORNER_INVALID`.
    pub const CORNER_INVALID: Self = Self(255);

    /// `operator <` in a constant expression (`IsValidCorner` is `constexpr`), where the
    /// `PartialOrd` trait is not usable.
    #[must_use]
    pub const fn lt(self, other: Self) -> bool {
        self.0 < other.0
    }
}

impl Slope {
    /// `operator &` in a constant expression (`RemoveHalftileSlope` is `constexpr`), where
    /// the operator traits are not usable.
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
    /// `operator ~` in a constant expression, where the operator traits are not usable.
    #[must_use]
    pub const fn complement(self) -> Self {
        Self(!self.0)
    }

    /// a flat tile
    pub const SLOPE_FLAT: Self = Self(0);
    /// the west corner of the tile is raised
    pub const SLOPE_W: Self = Self(1);
    /// the south corner of the tile is raised
    pub const SLOPE_S: Self = Self(2);
    /// the east corner of the tile is raised
    pub const SLOPE_E: Self = Self(4);
    /// the north corner of the tile is raised
    pub const SLOPE_N: Self = Self(8);
    /// indicates the slope is steep
    pub const SLOPE_STEEP: Self = Self(16);
    /// north and west corner are raised
    pub const SLOPE_NW: Self = Self(Self::SLOPE_N.0 | Self::SLOPE_W.0);
    /// south and west corner are raised
    pub const SLOPE_SW: Self = Self(Self::SLOPE_S.0 | Self::SLOPE_W.0);
    /// south and east corner are raised
    pub const SLOPE_SE: Self = Self(Self::SLOPE_S.0 | Self::SLOPE_E.0);
    /// north and east corner are raised
    pub const SLOPE_NE: Self = Self(Self::SLOPE_N.0 | Self::SLOPE_E.0);
    /// east and west corner are raised
    pub const SLOPE_EW: Self = Self(Self::SLOPE_E.0 | Self::SLOPE_W.0);
    /// north and south corner are raised
    pub const SLOPE_NS: Self = Self(Self::SLOPE_N.0 | Self::SLOPE_S.0);
    /// bit mask containing all 'simple' slopes
    pub const SLOPE_ELEVATED: Self =
        Self(Self::SLOPE_N.0 | Self::SLOPE_E.0 | Self::SLOPE_S.0 | Self::SLOPE_W.0);
    /// north, west and south corner are raised
    pub const SLOPE_NWS: Self = Self(Self::SLOPE_N.0 | Self::SLOPE_W.0 | Self::SLOPE_S.0);
    /// west, south and east corner are raised
    pub const SLOPE_WSE: Self = Self(Self::SLOPE_W.0 | Self::SLOPE_S.0 | Self::SLOPE_E.0);
    /// south, east and north corner are raised
    pub const SLOPE_SEN: Self = Self(Self::SLOPE_S.0 | Self::SLOPE_E.0 | Self::SLOPE_N.0);
    /// east, north and west corner are raised
    pub const SLOPE_ENW: Self = Self(Self::SLOPE_E.0 | Self::SLOPE_N.0 | Self::SLOPE_W.0);
    /// a steep slope falling to east (from west)
    pub const SLOPE_STEEP_W: Self = Self(Self::SLOPE_STEEP.0 | Self::SLOPE_NWS.0);
    /// a steep slope falling to north (from south)
    pub const SLOPE_STEEP_S: Self = Self(Self::SLOPE_STEEP.0 | Self::SLOPE_WSE.0);
    /// a steep slope falling to west (from east)
    pub const SLOPE_STEEP_E: Self = Self(Self::SLOPE_STEEP.0 | Self::SLOPE_SEN.0);
    /// a steep slope falling to south (from north)
    pub const SLOPE_STEEP_N: Self = Self(Self::SLOPE_STEEP.0 | Self::SLOPE_ENW.0);
    /// one halftile is leveled (non continuous slope)
    pub const SLOPE_HALFTILE: Self = Self(32);
    /// three bits used for halftile slopes
    pub const SLOPE_HALFTILE_MASK: Self = Self(224);
    /// the west halftile is leveled (non continuous slope)
    pub const SLOPE_HALFTILE_W: Self = Self(Self::SLOPE_HALFTILE.0 | (Corner::CORNER_W.0 << 6));
    /// the south halftile is leveled (non continuous slope)
    pub const SLOPE_HALFTILE_S: Self = Self(Self::SLOPE_HALFTILE.0 | (Corner::CORNER_S.0 << 6));
    /// the east halftile is leveled (non continuous slope)
    pub const SLOPE_HALFTILE_E: Self = Self(Self::SLOPE_HALFTILE.0 | (Corner::CORNER_E.0 << 6));
    /// the north halftile is leveled (non continuous slope)
    pub const SLOPE_HALFTILE_N: Self = Self(Self::SLOPE_HALFTILE.0 | (Corner::CORNER_N.0 << 6));
}

impl Foundation {
    /// The tile has no foundation, the slope remains unchanged.
    pub const FOUNDATION_NONE: Self = Self(0);
    /// The tile is leveled up to a flat slope.
    pub const FOUNDATION_LEVELED: Self = Self(1);
    /// The tile has an along X-axis inclined foundation.
    pub const FOUNDATION_INCLINED_X: Self = Self(2);
    /// The tile has an along Y-axis inclined foundation.
    pub const FOUNDATION_INCLINED_Y: Self = Self(3);
    /// The tile has a steep slope. The lowest corner is raised by a foundation to allow building railroad on the lower halftile.
    pub const FOUNDATION_STEEP_LOWER: Self = Self(4);
    /// The tile has a steep slope. The lowest corner is raised by a foundation and the upper halftile is leveled.
    pub const FOUNDATION_STEEP_BOTH: Self = Self(5);
    /// Level west halftile non-continuously.
    pub const FOUNDATION_HALFTILE_W: Self = Self(6);
    /// Level south halftile non-continuously.
    pub const FOUNDATION_HALFTILE_S: Self = Self(7);
    /// Level east halftile non-continuously.
    pub const FOUNDATION_HALFTILE_E: Self = Self(8);
    /// Level north halftile non-continuously.
    pub const FOUNDATION_HALFTILE_N: Self = Self(9);
    /// Foundation for `TRACK_BIT_LEFT`, but not a leveled foundation.
    pub const FOUNDATION_RAIL_W: Self = Self(10);
    /// Foundation for `TRACK_BIT_LOWER`, but not a leveled foundation.
    pub const FOUNDATION_RAIL_S: Self = Self(11);
    /// Foundation for `TRACK_BIT_RIGHT`, but not a leveled foundation.
    pub const FOUNDATION_RAIL_E: Self = Self(12);
    /// Foundation for `TRACK_BIT_UPPER`, but not a leveled foundation.
    pub const FOUNDATION_RAIL_N: Self = Self(13);
    /// Used inside "`rail_cmd.cpp`" to indicate invalid slope/track combination.
    pub const FOUNDATION_INVALID: Self = Self(255);
}

crate::base_bitset_type::impl_bitset_ops!(Slope);
