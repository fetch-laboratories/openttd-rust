/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Helpers of `tile_map.h` for the audited map view.
//! `None` denotes an unavailable raw backend or a failed native precondition.
use crate::map_func::TileTypeAccess;
use crate::services_assert::{native_assert, native_check};
use crate::settings_type::settings_game;
use crate::slope_type::Slope;
use crate::tile_type::TileIndex;
use crate::tile_type::TileType;
use crate::tile_type::TropicZone;

#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
/// `IsTileType`: whether `GetTileType` of the tile is `kind`.
pub(crate) fn is_tile_type(s: &crate::services::Services, tile: TileIndex, kind: TileType) -> bool {
    crate::map_func::World::new(s).is_tile_type(tile, kind)
}
impl crate::map_func::World<'_> {
    /// `IsTileType`: whether `GetTileType` of the tile is `kind`, through this entry's
    /// descriptor.
    #[inline]
    #[must_use]
    pub fn is_tile_type(&self, tile: TileIndex, kind: TileType) -> bool {
        self.kind(tile) == kind
    }
}

#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_type(m: &TileTypeAccess, t: TileIndex) -> Option<TileType> {
    let fields = m.require_range(t)?;
    Some(get_tile_type_from_fields(&fields))
}
/// `GetTileType`'s bit extraction after the caller's original range assertion.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_type_from_fields(fields: &crate::map_func::TileFields<'_>) -> TileType {
    TileType::from_underlying(crate::bitmath_func::gb_u8(fields.r#type(), 4, 4))
}
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tropic_zone(m: &TileTypeAccess, t: TileIndex) -> Option<TropicZone> {
    let fields = m.require_range(t)?;
    Some(TropicZone::from_underlying(crate::bitmath_func::gb_u8(
        fields.r#type(),
        0,
        2,
    )))
}

impl crate::map_func::World<'_> {
    /// `GetTropicZone`: returns the tropic zone of a tile.
    #[inline]
    #[must_use]
    pub fn get_tropic_zone(&self, t: TileIndex) -> TropicZone {
        self.asserted(move |m| get_tropic_zone(m, t))
    }
}
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn is_valid_tile(m: &TileTypeAccess, t: TileIndex, count: u32) -> Option<bool> {
    m.available(TileIndex::from_base(0))?;
    Some(t < count && get_tile_type(m, t)? != TileType::MP_VOID)
}
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn tile_height(m: &TileTypeAccess, t: TileIndex) -> Option<i32> {
    let fields = m.require_range(t)?;
    Some(i32::from(fields.height()))
}
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn corners(m: &TileTypeAccess, t: TileIndex, x: u32, y: u32) -> Option<[i32; 4]> {
    // The original reads `TileHeight(tile)` first of the four; its range assertion is the
    // first that can fail, since the coordinate arithmetic asserts nothing, and its
    // `require_range` refuses an empty allocation before `Map::MaxY`'s subtraction.
    let north = tile_height(m, t)?;
    let map = crate::map_func::Map::from_log_x(x.trailing_zeros());
    let x1 = map.tile_x(t);
    let y1 = map.tile_y(t);
    let x2 = (x1 + 1).min(map.max_x());
    let y2 = (y1 + 1).min(crate::map_func::Map::max_y(y));
    Some([
        north,                                // N corner
        tile_height(m, map.tile_xy(x2, y1))?, // W corner
        tile_height(m, map.tile_xy(x1, y2))?, // E corner
        tile_height(m, map.tile_xy(x2, y2))?, // S corner
    ])
}
/// `GetTileSlopeGivenHeight`, also called by `GetTileSlopeZ` in the original.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn get_tile_slope_given_height([n, w, e, s]: [i32; 4]) -> (Slope, i32) {
    /* Due to the fact that tiles must connect with each other without leaving gaps, the
     * biggest difference in height between any corner and 'min' is between 0, 1, or 2.
     *
     * Also, there is at most 1 corner with height difference of 2.
     */
    let low = n.min(w).min(e.min(s));
    let high = n.max(w).max(e.max(s));
    let mut slope = Slope::SLOPE_FLAT;
    for (h, bit) in [
        (n, Slope::SLOPE_N),
        (w, Slope::SLOPE_W),
        (e, Slope::SLOPE_E),
        (s, Slope::SLOPE_S),
    ] {
        if h != low {
            slope |= bit;
        }
    }
    if high - low == 2 {
        slope |= Slope::SLOPE_STEEP;
    }
    (slope, low)
}
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_slope_z(
    m: &TileTypeAccess,
    t: TileIndex,
    x: u32,
    y: u32,
) -> Option<(Slope, i32)> {
    Some(get_tile_slope_given_height(corners(m, t, x, y)?))
}
/// `IsTileFlat` without the height output: each corner is read only while the
/// earlier ones match, as the original returns at the first difference.
#[inline]
pub(crate) fn is_tile_flat(m: &TileTypeAccess, t: TileIndex, x: u32, y: u32) -> Option<bool> {
    Some(is_tile_flat_height(m, t, x, y)?.0)
}
/// `IsTileFlat(tile, &h)`: whether the tile is flat, and its north corner's height, which is
/// `h` when it is. Each corner is read only while the earlier ones match, as the original
/// returns at the first difference.
#[inline]
pub(crate) fn is_tile_flat_height(
    m: &TileTypeAccess,
    t: TileIndex,
    x: u32,
    y: u32,
) -> Option<(bool, i32)> {
    m.available(t)?;
    let map = crate::map_func::Map::from_log_x(x.trailing_zeros());
    let x1 = map.tile_x(t);
    let y1 = map.tile_y(t);
    let x2 = (x1 + 1).min(map.max_x());
    let y2 = (y1 + 1).min(crate::map_func::Map::max_y(y));
    let height = tile_height(m, t)?;
    for corner in [
        map.tile_xy(x2, y1),
        map.tile_xy(x1, y2),
        map.tile_xy(x2, y2),
    ] {
        if tile_height(m, corner)? != height {
            return Some((false, height));
        }
    }
    Some((true, height))
}
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_z(m: &TileTypeAccess, t: TileIndex, x: u32, y: u32) -> Option<i32> {
    let [north, west, east, south] = corners(m, t, x, y)?;
    Some(
        north // N corner
            .min(west) // W corner
            .min(east) // E corner
            .min(south), // S corner
    )
}

/// `IsTileOwner`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub fn is_tile_owner(
    s: &crate::services::Services,
    tile: TileIndex,
    owner: crate::company_type::Owner,
) -> bool {
    crate::map_func::World::new(s).is_tile_owner(tile, owner)
}

/// `TileHash`, preserving the source unsigned subtraction.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn tile_hash(x: u32, y: u32) -> u32 {
    ((x >> 4) ^ (x >> 6) ^ (y >> 4)).wrapping_sub(y >> 6)
}

/// `TileHash2Bit` calls the canonical hash before extracting its low bits.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn tile_hash_2bit(x: u32, y: u32) -> u32 {
    crate::bitmath_func::gb(tile_hash(x, y), 0, 2)
}

/// `GetTilePixelSlope`, preserving unsigned `TILE_HEIGHT` multiplication.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_pixel_slope(
    map: &TileTypeAccess,
    tile: TileIndex,
    x: u32,
    y: u32,
) -> Option<(Slope, i32)> {
    let (slope, height_z) = get_tile_slope_z(map, tile, x, y)?;
    Some((
        slope,
        height_z
            .cast_unsigned()
            .wrapping_mul(crate::tile_type::TILE_HEIGHT)
            .cast_signed(),
    ))
}
/// `GetTileMaxZ`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_max_z(map: &TileTypeAccess, tile: TileIndex, x: u32, y: u32) -> Option<i32> {
    let [north, west, east, south] = corners(map, tile, x, y)?;
    Some(
        north // N corner
            .max(west) // W corner
            .max(east) // E corner
            .max(south), // S corner
    )
}
/// `GetTileMaxPixelZ`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_max_pixel_z(
    map: &TileTypeAccess,
    tile: TileIndex,
    x: u32,
    y: u32,
) -> Option<i32> {
    Some(
        get_tile_max_z(map, tile, x, y)?
            .cast_unsigned()
            .wrapping_mul(crate::tile_type::TILE_HEIGHT)
            .cast_signed(),
    )
}
/// `TileHeightOutsideMap`, including signed clamping after the caller's conversion.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn tile_height_outside_map(
    tiles: &TileTypeAccess,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Option<i32> {
    let map = crate::map_func::Map::from_log_x(width.trailing_zeros());
    tile_height(
        tiles,
        TileIndex::from_base(
            map.tile_xy(
                crate::math::clamp(x, 0, map.max_x().cast_signed()).cast_unsigned(),
                crate::math::clamp(y, 0, crate::map_func::Map::max_y(height).cast_signed())
                    .cast_unsigned(),
            )
            .base(),
        ),
    )
}
/// `GetTilePixelSlopeOutsideMap`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_tile_pixel_slope_outside_map(
    map: &TileTypeAccess,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Option<(Slope, i32)> {
    let north = tile_height_outside_map(map, x, y, width, height)?; // N corner.
    let west = tile_height_outside_map(map, x.wrapping_add(1), y, width, height)?; // W corner.
    let east = tile_height_outside_map(map, x, y.wrapping_add(1), width, height)?; // E corner.
    let south = tile_height_outside_map(map, x.wrapping_add(1), y.wrapping_add(1), width, height)?; // S corner.
    let (slope, height_z) = get_tile_slope_given_height([north, west, east, south]);
    Some((
        slope,
        height_z
            .cast_unsigned()
            .wrapping_mul(crate::tile_type::TILE_HEIGHT)
            .cast_signed(),
    ))
}

impl TileTypeAccess {
    /// Run a header helper whose `None` is a failed precondition. The failure retries as a
    /// reporting reader, each source assertion reported through the native policy, where
    /// `shared` has a movement table; a reader whose table has none keeps the
    /// `live map scalar` panic, as `World::kind`'s does.
    ///
    /// `read` owns its captures (`'static`) and is copied into the retry, so a caller's
    /// locals stay in registers on the successful path instead of being stored for a
    /// reference the out-of-line retry would take.
    #[expect(
        clippy::inline_always,
        reason = "keeps the caller's locals in registers on the successful path with an out-of-line retry"
    )]
    #[inline(always)]
    pub(crate) fn asserted<T>(
        &self,
        shared: &crate::services::Services,
        read: impl Fn(&TileTypeAccess) -> Option<T> + Copy + 'static,
    ) -> T {
        match read(self) {
            Some(value) => value,
            None => self.asserted_retry(shared, read),
        }
    }
    /// [`Self::asserted`]'s retry, kept out of line so that each reader inlines only its
    /// first read; it reads whether `shared` has a movement table only after a failed read.
    #[cold]
    #[inline(never)]
    pub(crate) fn asserted_retry<T>(
        &self,
        shared: &crate::services::Services,
        read: impl FnOnce(&TileTypeAccess) -> Option<T>,
    ) -> T {
        (!shared.movement.is_null())
            .then(|| self.with_native_assert(read))
            .flatten()
            .expect("live map scalar")
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "GB returns the original field width"
)]
impl crate::map_func::World<'_> {
    /// `GetTileOwner`: returns the owner of a tile, which is no house and no industry.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    #[must_use]
    pub fn owner(&self, t: TileIndex) -> crate::company_type::Owner {
        native_assert!(self.assertions() => self.is_valid_tile(t));
        native_assert!(self.assertions() => self.kind(t) != TileType::MP_HOUSE);
        native_assert!(self.assertions() => self.kind(t) != TileType::MP_INDUSTRY);
        crate::company_type::CompanyID::from_base(crate::bitmath_func::gb(
            u32::from(Self::byte(self.types.m1(t))),
            0,
            5,
        ) as u8)
    }
    /// `SetTileOwner`: sets the owner of a tile. Not for house or industry tiles, whose
    /// owner is not stored in `m1`.
    #[inline]
    pub(crate) fn set_tile_owner(&self, tile: TileIndex, owner: crate::company_type::Owner) {
        native_assert!(self.assertions() => self.is_valid_tile(tile));
        native_assert!(self.assertions() => self.kind(tile) != TileType::MP_HOUSE);
        native_assert!(self.assertions() => self.kind(tile) != TileType::MP_INDUSTRY);
        let mut m1 = Self::byte(self.types.m1(tile));
        crate::bitmath_func::sb_u8(&mut m1, 0, 5, owner.base());
        self.types.set_m1(tile, m1);
    }
    /// `GetAnimationFrame`: get the current animation frame. Requires a house, object,
    /// industry or station tile.
    #[inline]
    pub(crate) fn get_animation_frame(&self, t: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_animation_tile_type(t));
        Self::byte(self.types.m7(t))
    }
    /// `SetAnimationFrame`: set a new animation frame. Requires a house, object, industry or
    /// station tile.
    #[inline]
    pub(crate) fn set_animation_frame(&self, t: TileIndex, frame: u8) {
        native_assert!(self.assertions() => self.is_animation_tile_type(t));
        self.types.set_m7(t, frame);
    }
    /// The precondition `GetAnimationFrame` and `SetAnimationFrame` assert.
    fn is_animation_tile_type(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_HOUSE)
            || self.is_tile_type(t, TileType::MP_OBJECT)
            || self.is_tile_type(t, TileType::MP_INDUSTRY)
            || self.is_tile_type(t, TileType::MP_STATION)
    }
    /// `IsTileOwner`: checks if a tile belongs to the given owner.
    #[inline]
    #[must_use]
    pub fn is_tile_owner(&self, tile: TileIndex, owner: crate::company_type::Owner) -> bool {
        self.owner(tile) == owner
    }
    /// `Map::SizeX` and `Map::SizeY` of the acquired allocation.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.dimensions.size_x(), self.size_y())
    }
    /// `Map::Size` of the acquired allocation, the count that it holds.
    #[must_use]
    pub fn map_size(&self) -> u32 {
        self.types.count()
    }
    /// Run a header helper with the entry's reporting reader at each source assertion.
    /// `read` owns its captures, as [`TileTypeAccess::asserted`]'s does.
    #[expect(
        clippy::inline_always,
        reason = "keeps the caller's locals in registers on the successful path with an out-of-line retry"
    )]
    #[inline(always)]
    pub(crate) fn asserted<T>(
        &self,
        read: impl Fn(&TileTypeAccess) -> Option<T> + Copy + 'static,
    ) -> T {
        match read(&self.types) {
            Some(value) => value,
            None => self.asserted_retry(read),
        }
    }
    /// [`Self::asserted`]'s retry, out of line: it reads whether the shared table has a
    /// movement table only after a failed read.
    #[cold]
    #[inline(never)]
    fn asserted_retry<T>(&self, read: impl FnOnce(&TileTypeAccess) -> Option<T>) -> T {
        self.types.asserted_retry(self.shared, read)
    }
    /// The retry of a reader of the map's size, `Map::SizeX()` and `Map::SizeY()`: each such
    /// reader calls its helper directly with the size, and hands only the helper and `at`,
    /// the tile or coordinates, to this retry, which reads the size again (nothing between
    /// the two reads writes it). A closure that captured the size would be too large to reach
    /// the retry in registers, so its captures would be stored on the successful path; a
    /// helper called through a generic parameter loses its own inline attribute.
    #[cold]
    #[inline(never)]
    fn asserted_sized_retry<A, T>(
        &self,
        at: A,
        read: impl FnOnce(&TileTypeAccess, A, u32, u32) -> Option<T>,
    ) -> T {
        let (x, y) = self.size();
        self.asserted_retry(move |m| read(m, at, x, y))
    }
    /// `GetTilePixelSlope`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn tile_pixel_slope(&self, t: TileIndex) -> (Slope, i32) {
        let (x, y) = self.size();
        match get_tile_pixel_slope(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, get_tile_pixel_slope),
        }
    }
    /// `TileHeight`.
    #[inline]
    #[must_use]
    pub fn tile_height(&self, t: TileIndex) -> i32 {
        self.asserted(move |m| tile_height(m, t))
    }
    /// `TilePixelHeight`.
    #[inline]
    pub(crate) fn tile_pixel_height(&self, t: TileIndex) -> i32 {
        self.tile_height(t) * crate::tile_type::TILE_HEIGHT.cast_signed()
    }
    /// `TileHeightOutsideMap`.
    #[inline]
    pub(crate) fn tile_height_outside_map(&self, x: i32, y: i32) -> i32 {
        let (width, height) = self.size();
        match tile_height_outside_map(&self.types, x, y, width, height) {
            Some(value) => value,
            None => self.asserted_sized_retry((x, y), |m, (x, y), width, height| {
                tile_height_outside_map(m, x, y, width, height)
            }),
        }
    }
    /// `TilePixelHeightOutsideMap`.
    #[inline]
    pub(crate) fn tile_pixel_height_outside_map(&self, x: i32, y: i32) -> i32 {
        self.tile_height_outside_map(x, y) * crate::tile_type::TILE_HEIGHT.cast_signed()
    }
    /// `GetTilePixelSlopeOutsideMap`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn tile_pixel_slope_outside_map(&self, x: i32, y: i32) -> (Slope, i32) {
        let (width, height) = self.size();
        match get_tile_pixel_slope_outside_map(&self.types, x, y, width, height) {
            Some(value) => value,
            None => self.asserted_sized_retry((x, y), |m, (x, y), width, height| {
                get_tile_pixel_slope_outside_map(m, x, y, width, height)
            }),
        }
    }
    /// `GetTileSlopeZ`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    #[must_use]
    pub fn tile_slope_z(&self, t: TileIndex) -> (Slope, i32) {
        let (_, size_y) = self.size();
        if t < self.types.count() {
            // Clamped corners of an in-range tile are in range: no `TileHeight` assertion fails.
            let map = self.dimensions;
            let (x1, y1) = (map.tile_x(t), map.tile_y(t));
            let x2 = (x1 + 1).min(map.max_x());
            let y2 = (y1 + 1).min(crate::map_func::Map::max_y(size_y));
            let height = |c: TileIndex| {
                self.types
                    .require_range(c)
                    .map_or(0, |f| i32::from(f.height()))
            };
            return get_tile_slope_given_height([
                height(t),                   // Height of the North corner.
                height(map.tile_xy(x2, y1)), // Height of the West corner.
                height(map.tile_xy(x1, y2)), // Height of the East corner.
                height(map.tile_xy(x2, y2)), // Height of the South corner.
            ]);
        }
        self.tile_slope_z_outside(t)
    }
    // An out-of-range tile keeps the native assertion policy of each `TileHeight`.
    #[cold]
    #[inline(never)]
    fn tile_slope_z_outside(&self, t: TileIndex) -> (Slope, i32) {
        let (x, y) = self.size();
        match get_tile_slope_z(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, get_tile_slope_z),
        }
    }
    /// `GetTileZ`.
    #[inline]
    pub(crate) fn tile_z(&self, t: TileIndex) -> i32 {
        let (x, y) = self.size();
        match get_tile_z(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, get_tile_z),
        }
    }
    /// The heights of a tile's corners, for a caller that needs both `GetTileZ` and
    /// `GetTileMaxZ`.
    #[inline]
    pub(crate) fn tile_corners(&self, t: TileIndex) -> [i32; 4] {
        let (x, y) = self.size();
        match corners(&self.types, t, x, y) {
            Some(corners) => corners,
            None => self.asserted_sized_retry(t, corners),
        }
    }
    /// `GetTilePixelZ`.
    #[inline]
    pub(crate) fn tile_pixel_z(&self, t: TileIndex) -> i32 {
        self.tile_z(t) * crate::tile_type::TILE_HEIGHT.cast_signed()
    }
    /// `GetTileMaxZ`.
    #[inline]
    #[must_use]
    pub fn tile_max_z(&self, t: TileIndex) -> i32 {
        let (x, y) = self.size();
        match get_tile_max_z(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, get_tile_max_z),
        }
    }
    /// `GetTileSlope`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    #[must_use]
    pub fn tile_slope(&self, t: TileIndex) -> Slope {
        self.tile_slope_z(t).0
    }
    /// `IsValidTile`: checks if a tile is valid, i.e. inside the map and not a void tile.
    #[must_use]
    pub fn is_valid_tile(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_valid_tile(m, t, m.count()))
    }
    /// `IsTileFlat` without the height output.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn tile_flat(&self, t: TileIndex) -> bool {
        let (x, y) = self.size();
        match is_tile_flat(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, is_tile_flat),
        }
    }
    /// `IsTileFlat(tile, &h)`: the tile's height if it is flat, else `None`.
    #[inline]
    pub(crate) fn tile_flat_height(&self, t: TileIndex) -> Option<i32> {
        let (x, y) = self.size();
        let (flat, height) = match is_tile_flat_height(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, is_tile_flat_height),
        };
        flat.then_some(height)
    }
    /// `GetTileMaxPixelZ`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile map/slope/height helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn tile_max_pixel_z(&self, t: TileIndex) -> i32 {
        let (x, y) = self.size();
        match get_tile_max_pixel_z(&self.types, t, x, y) {
            Some(value) => value,
            None => self.asserted_sized_retry(t, get_tile_max_pixel_z),
        }
    }
}

/// `TileHeight`; a failed `tile < Map::Size()` calls the native assertion.
#[expect(
    clippy::cast_sign_loss,
    reason = "`tile_height` reads a byte, so its i32 is nonnegative"
)]
pub(crate) fn tile_height_in(w: &crate::map_func::World<'_>, t: TileIndex) -> u32 {
    tile_height(&w.types, t).map_or_else(
        || {
            native_assert!(t < w.types.count());
            0
        },
        |height| height as u32,
    )
}
/// `IsInnerTile`; `freeform_edges` reads `construction.freeform_edges`, only in the
/// final operand and only for a tile on the upper edges, as the original does.
pub(crate) fn is_inner_tile(
    w: &crate::map_func::World<'_>,
    t: TileIndex,
    freeform_edges: impl FnOnce() -> bool,
) -> bool {
    native_assert!(t < w.types.count());
    let map = w.dimensions;
    let x = map.tile_x(t);
    let y = map.tile_y(t);
    x < map.max_x()
        && y < crate::map_func::Map::max_y(w.size_y())
        && ((x > 0 && y > 0) || !freeform_edges())
}
/// `SetTileHeight`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`tile.height() = height` stores the low byte"
)]
pub(crate) fn set_tile_height(w: &crate::map_func::World<'_>, t: TileIndex, height: u32) {
    native_assert!(t < w.types.count());
    native_check!(height <= crate::tile_type::MAX_TILE_HEIGHT);
    w.types.set_height(t, height as u8);
}
/// `SetTileType`; the inner-tile assertion reads `freeform_edges` only in assertion builds.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`SB` assigns the promoted result to a byte"
)]
pub(crate) fn set_tile_type(
    w: &crate::map_func::World<'_>,
    t: TileIndex,
    kind: TileType,
    freeform_edges: impl FnOnce() -> bool,
) {
    native_assert!(t < w.types.count());
    /* VOID tiles (and no others) are exactly allowed at the lower left and right
     * edges of the map. If _settings_game.construction.freeform_edges is true,
     * the upper edges of the map are also VOID tiles. */
    if w.types.assertions() {
        native_check!(is_inner_tile(w, t, freeform_edges) == (kind != TileType::MP_VOID));
    }
    let mut value = u32::from(crate::map_func::World::byte(w.types.r#type(t)));
    crate::bitmath_func::sb(&mut value, 4, 4, u32::from(kind.to_underlying()));
    w.types.set_kind(t, value as u8);
}

impl crate::map_func::World<'_> {
    /// `SetTileType`: set the type of a tile, with `construction.freeform_edges` read for the
    /// inner-tile assertion in asserting builds.
    #[inline]
    pub(crate) fn set_tile_type(&self, t: TileIndex, kind: TileType) {
        set_tile_type(self, t, kind, || {
            settings_game().construction.freeform_edges.get()
        });
    }

    /// `SetTropicZone`: set the tropic zone. Requires `tile < Map::Size()`.
    #[inline]
    pub(crate) fn set_tropic_zone(&self, tile: TileIndex, r#type: TropicZone) {
        native_assert!(tile < self.types.count());
        native_assert!(self.assertions() => !self.is_tile_type(tile, TileType::MP_VOID)
            || r#type == TropicZone::TROPICZONE_NORMAL);
        let mut value = Self::byte(self.types.r#type(tile));
        crate::bitmath_func::sb_u8(&mut value, 0, 2, r#type.to_underlying());
        self.types.set_kind(tile, value);
    }
}

#[cfg(test)]
mod tests {
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::road_type::RoadTramType;
    use crate::tile_type::TileIndex;
    use std::cell::Cell;

    thread_local! {
        static ASSERTS: Cell<u32> = const { Cell::new(0) };
        static MOVEMENT: crate::movement::MovementServices = const { crate::test_tables::MOVEMENT };
    }
    /// A native assertion that returns, counting each failure.
    extern "C" fn count_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        ASSERTS.set(ASSERTS.get() + 1);
    }

    /// `Map::Size()` is 4096 of 64 by 64; tile 4096 lies past it but inside
    /// these backing arrays, where the assertion-disabled original reads it.
    fn tiles() -> (Vec<BaseTileLayout>, Vec<ExtendedTileLayout>) {
        let mut base: Vec<BaseTileLayout> = (0..8192)
            .map(|_| BaseTileLayout {
                r#type: crate::tile_type::TileType::MP_CLEAR.to_underlying() << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let mut extended: Vec<ExtendedTileLayout> = (0..8192)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        // A clear tile whose road fields hold normal road, one-way bits 2, road
        // bits 11, tram bits 14, road type 45, tram type 37 and roadworks.
        base[5].m5 = 0b0010_1011;
        base[5].m3 = 0x0e;
        base[5].m4 = 0b1010_1101;
        extended[5].m8 = (37 << 6) | 5;
        extended[5].m6 = 6 << 3;
        for tile in [6, 4096] {
            base[tile].m5 = 0b0110_1011;
            base[tile].m3 = 0x0e;
            base[tile].m4 = 0b1010_1101;
            extended[tile].m8 = (37 << 6) | 5;
            extended[tile].m6 = 6 << 3;
        }
        for (tile, height) in [(4096, 3), (4097, 4), (4032, 4), (4033, 5)] {
            base[tile].height = height;
        }
        // The padded tile past the map is in the tropic zone's desert bits.
        base[4096].r#type |= 1;
        (base, extended)
    }

    type Read = for<'a> fn(&World<'a>, u32) -> [i32; 2];
    type Case = (&'static str, Read, [[i32; 2]; 2], [u32; 3]);

    // Clear tiles 5, 6 and 4096 carry normal/crossing/crossing road bits.
    // Tile 4096 also fails GetTileType's range assertion, where it is called.
    const ROAD_CASES: &[Case] = &[
        (
            "GetRoadTileType",
            |w, t| {
                [
                    w.get_road_tile_type(TileIndex::from_base(t))
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[0, 0], [1, 0]],
            [1, 1, 2],
        ),
        (
            "IsNormalRoad",
            |w, t| [w.is_normal_road(TileIndex::from_base(t)).into(), 0],
            [[1, 0], [0, 0]],
            [1, 1, 2],
        ),
        (
            "IsNormalRoadTile",
            |w, t| [w.is_normal_road_tile(TileIndex::from_base(t)).into(), 0],
            [[0, 0]; 2],
            [0, 0, 1],
        ),
        (
            "GetDisallowedRoadDirections",
            |w, t| {
                [
                    w.get_disallowed_road_directions(TileIndex::from_base(t))
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[2, 0]; 2],
            [1, 2, 3],
        ),
        (
            "GetRoadBits road",
            |w, t| {
                [
                    w.get_road_bits(TileIndex::from_base(t), RoadTramType::RTT_ROAD)
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[11, 0]; 2],
            [1, 2, 3],
        ),
        (
            "GetRoadBits tram",
            |w, t| {
                [
                    w.get_road_bits(TileIndex::from_base(t), RoadTramType::RTT_TRAM)
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[14, 0]; 2],
            [1, 2, 3],
        ),
        (
            "GetRoadTypeRoad",
            |w, t| {
                [
                    w.get_road_type_road(TileIndex::from_base(t))
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[45, 0]; 2],
            [1, 1, 2],
        ),
        (
            "GetRoadTypeTram",
            |w, t| {
                [
                    w.get_road_type_tram(TileIndex::from_base(t))
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[37, 0]; 2],
            [1, 1, 2],
        ),
        // `assert(IsRoadDepot(t))` fails after `GetRoadTileType`'s own assertions, and only
        // where the native build asserts; the direction bits are read either way.
        (
            "GetRoadDepotDirection",
            |w, t| {
                [
                    w.get_road_depot_direction(TileIndex::from_base(t))
                        .to_underlying()
                        .into(),
                    0,
                ]
            },
            [[3, 0]; 2],
            [2, 2, 3],
        ),
        (
            "HasRoadWorks",
            |w, t| [w.has_road_works(TileIndex::from_base(t)).into(), 0],
            [[1, 0]; 2],
            [0; 3],
        ),
    ];

    /// `GetTropicZone` through the entry's assertion handler: past the map it asserts
    /// `tile < Map::Size()` once, then reads the bits.
    fn tropic_zone(w: &World<'_>, t: u32) -> [i32; 2] {
        let zone = w.asserted(move |m| super::get_tropic_zone(m, TileIndex::from_base(t)));
        [zone.to_underlying().into(), 0]
    }

    /// Returning native assertions preserve nested assertion sites and raw results.
    #[test]
    #[expect(unsafe_code, reason = "the raw reader over this test's arrays only")]
    fn failed_world_preconditions_assert_then_read_raw_bits() {
        use crate::slope_type::Slope;
        crate::services_assert::isolate_test!(isolate_test_check, count_failure);
        let (base, extended) = tiles();
        let height_cases: [(&str, Read, [i32; 2], u32); 5] = [
            (
                "GetTileSlopeZ",
                |w, t| {
                    let (slope, z) = w.tile_slope_z(TileIndex::from_base(t));
                    [slope.to_underlying().into(), z]
                },
                [
                    (Slope::SLOPE_W | Slope::SLOPE_S | Slope::SLOPE_E | Slope::SLOPE_STEEP)
                        .to_underlying()
                        .into(),
                    3,
                ],
                2,
            ),
            (
                "GetTilePixelSlope",
                |w, t| {
                    let (slope, z) = w.tile_pixel_slope(TileIndex::from_base(t));
                    [slope.to_underlying().into(), z]
                },
                [
                    (Slope::SLOPE_W | Slope::SLOPE_S | Slope::SLOPE_E | Slope::SLOPE_STEEP)
                        .to_underlying()
                        .into(),
                    24,
                ],
                2,
            ),
            (
                "GetTileMaxPixelZ",
                |w, t| [w.tile_max_pixel_z(TileIndex::from_base(t)), 0],
                [40, 0],
                2,
            ),
            (
                "GetTilePixelSlopeOutsideMap",
                |w, _| {
                    let (slope, z) = w.tile_pixel_slope_outside_map(0, 64);
                    [slope.to_underlying().into(), z]
                },
                [(Slope::SLOPE_W | Slope::SLOPE_S).to_underlying().into(), 32],
                0,
            ),
            ("GetTropicZone", tropic_zone, [1, 0], 1),
        ];
        let shared = crate::services::Services {
            movement: MOVEMENT.with(std::ptr::from_ref),
            ..crate::services::fixture()
        };
        for assertions in [true, false] {
            let road_cases = ROAD_CASES
                .iter()
                .flat_map(|&(name, read, expected, asserts)| {
                    [5, 6, 4096].into_iter().enumerate().map(move |(i, tile)| {
                        (name, read, tile, expected[usize::from(i != 0)], asserts[i])
                    })
                });
            let height_cases = height_cases
                .iter()
                .map(|&(name, read, expected, asserts)| (name, read, 4096, expected, asserts));
            for (name, read, tile, expected, asserts) in road_cases.chain(height_cases) {
                let allocation = TileTypeAllocation {
                    base: base.as_ptr(),
                    extended: extended.as_ptr(),
                    count: 4096,
                    assertions,
                };
                // SAFETY: Both arrays hold 8192 initialized tiles that outlive the reader.
                let types = unsafe { crate::map_func::TileTypeAccess::raw(allocation) };
                let world = World {
                    types,
                    shared: &shared,
                    dimensions: crate::map_func::Map::from_log_x(6),
                };
                crate::map_func::fixture::set(allocation, 6);
                for world in [world, World::new(&shared)] {
                    ASSERTS.set(0);
                    assert_eq!(
                        read(&world, tile),
                        expected,
                        "{name}, tile {tile}, assertions {assertions}"
                    );
                    let asserts = if assertions { asserts } else { 0 };
                    assert_eq!(
                        ASSERTS.get(),
                        asserts,
                        "{name}, tile {tile}, assertions {assertions}"
                    );
                }
            }
        }
    }

    thread_local! {
        /// The shared table whose map the relabelling handler rewrites.
        static RELABELLED: Cell<Option<&'static crate::services::Services>> = const { Cell::new(None) };
        static RELABEL: crate::movement::MovementServices = const { crate::test_tables::MOVEMENT };
    }
    /// Store `kind` in the high nibble of padded tile 4096's type byte, keeping its low bits.
    fn set_padded_kind(shared: &crate::services::Services, kind: crate::tile_type::TileType) {
        let world = World::new(shared);
        let tile = TileIndex::from_base(4096);
        let low = world.types.r#type(tile).expect("padded tile") & 15;
        world
            .types
            .set_kind(tile, (kind.to_underlying() << 4) | low);
    }
    /// A returning native assertion that counts each failure and makes the padded tile an
    /// industry, so a read that precedes the assertion still sees a house.
    extern "C" fn relabel_padded_tile(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        ASSERTS.set(ASSERTS.get() + 1);
        let shared = RELABELLED.get().expect("relabelling fixture");
        set_padded_kind(shared, crate::tile_type::TileType::MP_INDUSTRY);
    }

    /// `GetTileType` asserts `tile < Map::Size()` and then reads: tile 4096 of the 64 by 64
    /// map calls the native assertion once, whose returning handler makes the padded tile an
    /// industry, and then reads that type. With assertions off it reads the house with no
    /// call. `World::new`'s reader holds the handler; a reader stripped of it, as the tile
    /// loop's and the tree loop's are, retries through the shared table's. A bare reader with
    /// neither panics on this read.
    #[test]
    fn tile_type_past_the_map_asserts_then_reads_the_padded_tile() {
        use crate::tile_type::TileType;
        crate::services_assert::isolate_test!(isolate_test_check, relabel_padded_tile);
        // The handler writes through the allocation, so it is derived from a unique borrow.
        let (mut base, extended) = tiles();
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                movement: RELABEL.with(std::ptr::from_ref),
                ..crate::services::fixture()
            }));
        RELABELLED.set(Some(shared));
        for assertions in [true, false] {
            let allocation = TileTypeAllocation {
                base: base.as_mut_ptr().cast_const(),
                extended: extended.as_ptr(),
                count: 4096,
                assertions,
            };
            crate::map_func::fixture::set(allocation, 6);
            for stripped in [false, true] {
                set_padded_kind(shared, TileType::MP_HOUSE);
                let entry = World::new(shared);
                let world = if stripped {
                    World {
                        types: entry.types.without_native_assert(),
                        shared,
                        dimensions: entry.dimensions,
                    }
                } else {
                    entry
                };
                ASSERTS.set(0);
                let expected = if assertions {
                    TileType::MP_INDUSTRY
                } else {
                    TileType::MP_HOUSE
                };
                let case = format!("assertions {assertions}, stripped {stripped}");
                assert_eq!(world.kind(TileIndex::from_base(4096)), expected, "{case}");
                assert_eq!(ASSERTS.get(), u32::from(assertions), "{case}");
            }
        }
        RELABELLED.set(None);
    }

    /// `GetTileType` is the high half of the type byte, whatever the byte, on the first and the
    /// last tile of the live map: a write is read at once, and so is a map of another size.
    #[test]
    fn a_tile_type_is_the_high_half_of_its_byte_in_the_live_map() {
        for (log_x, log_y) in [(7, 6), (6, 6)] {
            let mut map = crate::map_func::fixture::TestMap::new(log_x, log_y);
            for tile in [0, (1 << (log_x + log_y)) - 1].map(TileIndex::from_base) {
                for byte in 0..=u8::MAX {
                    map.set_kind(tile, byte);
                    let kind = map.with_world(|w| w.kind(tile));
                    assert_eq!(kind.to_underlying(), byte >> 4, "{tile:?} {byte:#x}");
                }
            }
        }
    }

    /// `IsInnerTile`, `SetTileHeight` and `SetTileType` assert `tile < Map::Size()`
    /// themselves: tile 4096 of the 64 by 64 map fails that range assertion once each,
    /// although these backing arrays extend past it, and a returning handler resumes.
    #[test]
    fn setters_assert_the_map_size_range() {
        crate::services_assert::isolate_test!(isolate_test_check, count_failure);
        let (base, extended) = tiles();
        let shared = crate::services::Services {
            movement: MOVEMENT.with(std::ptr::from_ref),
            ..crate::services::fixture()
        };
        let allocation = TileTypeAllocation {
            base: base.as_ptr(),
            extended: extended.as_ptr(),
            count: 4096,
            assertions: true,
        };
        crate::map_func::fixture::set(allocation, 6);
        let world = World::new(&shared);
        let outside = crate::tile_type::TileIndex::from_base(4096);
        ASSERTS.set(0);
        let _ = super::is_inner_tile(&world, outside, || false);
        assert_eq!(ASSERTS.get(), 1, "IsInnerTile");
        ASSERTS.set(0);
        super::set_tile_height(&world, outside, 2);
        assert_eq!(ASSERTS.get(), 1, "SetTileHeight");
        ASSERTS.set(0);
        // The range assertion, then the inner-tile assertion's own range assertion; a void
        // type is not inner, so the type assertion holds.
        super::set_tile_type(&world, outside, crate::tile_type::TileType::MP_VOID, || {
            false
        });
        assert_eq!(ASSERTS.get(), 2, "SetTileType");
        // The setting is read only for an upper-edge tile inside the lower borders.
        let reads = std::cell::Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            true
        };
        for (tile, inner, expected) in [
            (65, true, 0),
            (63, false, 0),
            (4032, false, 0),
            (1, false, 1),
        ] {
            reads.set(0);
            assert_eq!(
                super::is_inner_tile(&world, crate::tile_type::TileIndex::from_base(tile), read),
                inner
            );
            assert_eq!(
                reads.get(),
                expected,
                "IsInnerTile setting reads, tile {tile}"
            );
        }
    }
}
