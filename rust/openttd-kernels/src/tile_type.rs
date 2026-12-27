/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `tile_type.h` values. `services.cpp` and `landscape.cpp` assert every value.

/// `TILE_SIZE`: tile edge length in world units.
pub const TILE_SIZE: u32 = 16;
/// `TILE_HEIGHT`, shared by raw-to-pixel map consumers.
pub const TILE_HEIGHT: u32 = 8;

/// `TILE_PIXELS`: pixel distance between tile columns/rows in `ZOOM_BASE`; the pin's `uint`, held
/// as the `int` the sums with it are stored to.
pub(crate) const TILE_PIXELS: i32 = 32;
/// `MAX_BUILDING_PIXELS`: maximum height of a building in pixels in `ZOOM_BASE`. (Also applies to
/// "bridge buildings" on the bridge floor.) Held as `TILE_PIXELS`.
pub(crate) const MAX_BUILDING_PIXELS: i32 = 200;

/// `MAX_VEHICLE_PIXEL_X`: maximum width of a vehicle in pixels in `ZOOM_BASE`.
pub(crate) const MAX_VEHICLE_PIXEL_X: i32 = 192;
/// `MAX_VEHICLE_PIXEL_Y`: maximum height of a vehicle in pixels in `ZOOM_BASE`.
pub(crate) const MAX_VEHICLE_PIXEL_Y: i32 = 96;

/// `MAX_TILE_HEIGHT`.
pub const MAX_TILE_HEIGHT: u32 = 255;

/// `TILE_UNIT_MASK`.
pub const TILE_UNIT_MASK: u32 = TILE_SIZE - 1;

/// Native `TileIndex` with its full original integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileIndex(u32);
crate::strong_typedef_type::impl_base!(TileIndex, u32);
impl TileIndex {
    /// Native invalid sentinel.
    pub const INVALID_TILE: Self = Self(u32::MAX);
}
/// `tile + TileIndexDiff`: the `StrongType` unsigned addition the original writes
/// by hand, distinct from `TileAdd`'s native `_DEBUG` assertions.
impl std::ops::Add<crate::map_type::TileIndexDiff> for TileIndex {
    type Output = Self;
    #[inline]
    fn add(self, rhs: crate::map_type::TileIndexDiff) -> Self {
        Self(self.0.wrapping_add_signed(rhs))
    }
}
/// `tile - TileIndexDiff`, the unsigned subtraction.
impl std::ops::Sub<crate::map_type::TileIndexDiff> for TileIndex {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: crate::map_type::TileIndexDiff) -> Self {
        Self(self.0.wrapping_sub(rhs.cast_unsigned()))
    }
}
/// `tile + uint32_t`: `StrongType::Integer`'s addition of the base integer.
impl std::ops::Add<u32> for TileIndex {
    type Output = Self;
    #[inline]
    fn add(self, rhs: u32) -> Self {
        Self(self.0.wrapping_add(rhs))
    }
}
/// `tile - uint32_t`: `StrongType::Integer`'s subtraction of the base integer.
impl std::ops::Sub<u32> for TileIndex {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: u32) -> Self {
        Self(self.0.wrapping_sub(rhs))
    }
}
/// `tile - tile`: `StrongType::Integer`'s subtraction of its own type.
impl std::ops::Sub for TileIndex {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.wrapping_sub(rhs.0))
    }
}
crate::strong_typedef_type::impl_base_compare!(TileIndex, u32);
/// `tile += TileIndexDiff`.
impl std::ops::AddAssign<crate::map_type::TileIndexDiff> for TileIndex {
    #[inline]
    fn add_assign(&mut self, rhs: crate::map_type::TileIndexDiff) {
        *self = *self + rhs;
    }
}

/// Native `TileType`, including unnamed uint8 values.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileType(u8);
crate::enum_type::impl_underlying!(TileType, u8);
impl TileType {
    /// Native `MP_CLEAR`.
    pub const MP_CLEAR: Self = Self(0);
    /// Native `MP_RAILWAY`.
    pub const MP_RAILWAY: Self = Self(1);
    /// Native `MP_ROAD`.
    pub const MP_ROAD: Self = Self(2);
    /// Native `MP_HOUSE`.
    pub const MP_HOUSE: Self = Self(3);
    /// Native `MP_TREES`.
    pub const MP_TREES: Self = Self(4);
    /// Native `MP_STATION`.
    pub const MP_STATION: Self = Self(5);
    /// Native `MP_WATER`.
    pub const MP_WATER: Self = Self(6);
    /// Native `MP_VOID`.
    pub const MP_VOID: Self = Self(7);
    /// Native `MP_INDUSTRY`.
    pub const MP_INDUSTRY: Self = Self(8);
    /// Native `MP_TUNNELBRIDGE`.
    pub const MP_TUNNELBRIDGE: Self = Self(9);
    /// Native `MP_OBJECT`.
    pub const MP_OBJECT: Self = Self(10);
}

/// `MAX_MAP_HEIGHT_LIMIT`.
pub const MAX_MAP_HEIGHT_LIMIT: u32 = MAX_TILE_HEIGHT;
/// Lowest possible peak value for heightmap creation.
pub const MIN_HEIGHTMAP_HEIGHT: u32 = 1;
/// Lowest possible peak value for world generation.
pub const MIN_CUSTOM_TERRAIN_TYPE: u32 = 1;
/// Lower bound of maximum allowed heightlevel (in the construction settings).
pub const MIN_MAP_HEIGHT_LIMIT: u32 = 15;
/// `MIN_SNOWLINE_HEIGHT`: minimum snowline height.
pub const MIN_SNOWLINE_HEIGHT: u32 = 2;
/// `DEF_SNOWLINE_HEIGHT`: default snowline height. The pin's `uint`, held as `u8` since every
/// user stores it to a `uint8_t` field.
pub const DEF_SNOWLINE_HEIGHT: u8 = 10;
/// Maximum allowed snowline height.
pub const MAX_SNOWLINE_HEIGHT: u32 = MAX_TILE_HEIGHT - 2;
/// Default snow coverage.
pub const DEF_SNOW_COVERAGE: u32 = 40;
/// Default desert coverage.
pub const DEF_DESERT_COVERAGE: u32 = 50;

/// Native `TropicZone`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TropicZone(u8);
crate::enum_type::impl_underlying!(TropicZone, u8);

impl TropicZone {
    /// Normal tropiczone
    pub const TROPICZONE_NORMAL: Self = Self(0);
    /// Tile is desert
    pub const TROPICZONE_DESERT: Self = Self(1);
    /// Rainforest tile
    pub const TROPICZONE_RAINFOREST: Self = Self(2);
}
