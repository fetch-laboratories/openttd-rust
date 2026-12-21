/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Inline helpers of `map_func.h` over map metadata captured per entry.
#![allow(unsafe_code)]
use crate::direction_type::{Axis, DiagDirection, Direction};
use crate::map_type::{TileIndexDiff, TileIndexDiffC};
#[cfg(any(feature = "native-debug", test))]
use crate::services_assert::native_check;
use crate::services_assert::{Site, native_assert};
use crate::tile_type::{TileIndex, TileType};
use std::panic::Location;

/// Map width captured per entry. Native `_DEBUG` builds also keep the address
/// of `Map::log_y` for `TileAdd`'s assertions; release builds carry only the width.
#[derive(Clone, Copy)]
pub struct Map {
    /// `Map::LogX()` captured for this synchronous entry.
    pub log_x: u32,
    // Address of Map::log_y, live across each entry and cached road context.
    // Geometry remains available when a fixture installs an empty allocation.
    #[cfg(any(feature = "native-debug", test))]
    log_y: *const u32,
}
// Release map contexts contain only the width.
#[cfg(not(any(feature = "native-debug", test)))]
const _: () = assert!(std::mem::size_of::<Map>() == std::mem::size_of::<u32>());
/// Native `_DEBUG`, a build-time choice: CMake enables `native-debug` exactly
/// for the configurations that define `_DEBUG` (checked in `services_ffi.h`).
#[cfg(all(feature = "native-debug", not(test)))]
#[inline]
const fn native_debug() -> bool {
    true
}
#[cfg(test)]
thread_local! {
    static TEST_NATIVE_DEBUG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Unit tests project either native build on the current thread.
#[cfg(test)]
fn native_debug() -> bool {
    TEST_NATIVE_DEBUG.get()
}
/// Run `body` at the native `_DEBUG` projection (or not) on this test thread.
#[cfg(test)]
pub(crate) fn with_native_debug<T>(debug: bool, body: impl FnOnce() -> T) -> T {
    let _guard = crate::test_kit::ScopedTls::set(&TEST_NATIVE_DEBUG, debug);
    body()
}
impl Map {
    /// `Map::Iterate`, over `Map::Size()` captured for a no-reset entry.
    #[inline]
    pub fn iterate(count: u32) -> impl DoubleEndedIterator<Item = TileIndex> + ExactSizeIterator {
        (0..count).map(TileIndex::from_base)
    }

    /// Width-only context for coordinate, distance and offset calculations.
    /// Original `TileAdd` callers use the native context from `MapStatics` instead.
    #[must_use]
    #[inline]
    pub const fn from_log_x(log_x: u32) -> Self {
        Self {
            log_x,
            #[cfg(any(feature = "native-debug", test))]
            log_y: std::ptr::null(),
        }
    }
    /// `Map::SizeX()`, from the dimension captured at entry.
    #[must_use]
    #[inline]
    pub fn size_x(self) -> u32 {
        1_u32 << self.log_x
    }
    /// `TileXY`, over the captured map width.
    #[must_use]
    #[inline]
    pub fn tile_xy(self, x: u32, y: u32) -> TileIndex {
        TileIndex::from_base(y.wrapping_shl(self.log_x).wrapping_add(x))
    }
    /// `TileVirtXY`, including the unsigned coordinate shifts and addition.
    #[must_use]
    #[inline]
    pub fn tile_virt_xy(self, x: u32, y: u32) -> TileIndex {
        self.tile_xy(x >> 4, y >> 4)
    }
    /// `Map::ScaleBySize`, preserving its pre-division unsigned shift.
    #[must_use]
    #[inline]
    pub fn scale_by_size(self, size_y: u32, n: u32) -> u32 {
        // Subtract 12 from the shift to prevent integer overflow
        // for large n; this is safe since the minimum map size is 64x64.
        let scaled = n.wrapping_shl(self.log_x + size_y.ilog2() - 12);
        crate::math::ceil_div(scaled, 1 << 4)
    }
    /// `Map::ScaleBySize1D`: scales the given value by the maps circumference, where the
    /// given value is for a 256 by 256 map.
    #[must_use]
    #[inline]
    pub fn scale_by_size_1d(self, size_y: u32, n: u32) -> u32 {
        // Normal circumference for the X+Y is 256+256 = 1<<9
        // Note, not actually taking the full circumference into account,
        // just half of it.
        crate::math::ceil_div(
            n.wrapping_shl(self.log_x)
                .wrapping_add(n.wrapping_shl(size_y.ilog2())),
            1 << 9,
        )
    }
    /// `AddTileIndexDiffCWrap`: add a coordinate offset, returning invalid if it
    /// would leave the map.
    #[must_use]
    #[inline]
    pub fn add_tile_index_diff_c_wrap(
        self,
        tile: TileIndex,
        diff: TileIndexDiffC,
        size_y: u32,
    ) -> TileIndex {
        let x = self.tile_x(tile).wrapping_add_signed(i32::from(diff.x));
        let y = self.tile_y(tile).wrapping_add_signed(i32::from(diff.y));
        // A negative value becomes a large positive value after the unsigned cast.
        if x >= self.size_x() || y >= size_y {
            TileIndex::INVALID_TILE
        } else {
            self.tile_xy(x, y)
        }
    }
    /// `Map::WrapToMap`, preserving the canonical power-of-two tile mask.
    #[must_use]
    #[inline]
    pub fn wrap_to_map(self, tile: TileIndex, size_y: u32) -> TileIndex {
        TileIndex::from_base(tile.base() & (self.size_x() * size_y - 1))
    }
    /// `RandomTileSeed`, using the original `Map::WrapToMap` helper.
    #[must_use]
    #[inline]
    pub fn random_tile_seed(self, size_y: u32, random: u32) -> TileIndex {
        self.wrap_to_map(TileIndex::from_base(random), size_y)
    }
    /// `TileAddWrap`, including freeform-edge exclusion.
    #[must_use]
    pub fn tile_add_wrap(
        self,
        tile: TileIndex,
        dx: i32,
        dy: i32,
        size_y: u32,
        freeform: bool,
    ) -> TileIndex {
        let x = self.tile_x(tile).wrapping_add_signed(dx);
        let y = self.tile_y(tile).wrapping_add_signed(dy);
        // Disallow void tiles at the north border.
        if (x == 0 || y == 0) && freeform {
            return TileIndex::INVALID_TILE;
        }
        // Are we about to wrap?
        if x >= self.max_x() || y >= Self::max_y(size_y) {
            return TileIndex::INVALID_TILE;
        }
        self.tile_xy(x, y)
    }
    /// `Map::MaxX`.
    #[must_use]
    #[inline]
    pub fn max_x(self) -> u32 {
        self.size_x() - 1
    }
    /// `Map::MaxY`, over the height captured at entry.
    #[must_use]
    #[inline]
    pub fn max_y(size_y: u32) -> u32 {
        size_y - 1
    }
    /// `TileX`.
    #[must_use]
    #[inline]
    pub fn tile_x(self, tile: TileIndex) -> u32 {
        tile.base() & (self.size_x() - 1)
    }
    /// `TileY`.
    #[must_use]
    #[inline]
    pub fn tile_y(self, tile: TileIndex) -> u32 {
        tile.base() >> self.log_x
    }
    /// `DistanceManhattan`: sum of the delta of the X and Y components.
    /// Also known as the L1 norm: the shortest distance over diagonal tracks or roads.
    #[must_use]
    #[inline]
    pub fn distance_manhattan(self, a: TileIndex, b: TileIndex) -> u32 {
        crate::math::delta(self.tile_x(a), self.tile_x(b))
            .wrapping_add(crate::math::delta(self.tile_y(a), self.tile_y(b)))
    }
    /// `DistanceMaxPlusManhattan`: gets the biggest distance component (x or y) between the two
    /// given tiles plus the Manhattan distance, i.e. two times the biggest distance component and
    /// once the smallest component.
    #[must_use]
    #[inline]
    pub fn distance_max_plus_manhattan(self, t0: TileIndex, t1: TileIndex) -> u32 {
        let dx = crate::math::delta(self.tile_x(t0), self.tile_x(t1));
        let dy = crate::math::delta(self.tile_y(t0), self.tile_y(t1));
        if dx > dy {
            dx.wrapping_mul(2).wrapping_add(dy)
        } else {
            dy.wrapping_mul(2).wrapping_add(dx)
        }
    }
    /// Original `DistanceMax`, the L-infinity norm.
    #[must_use]
    #[inline]
    pub fn distance_max(self, a: TileIndex, b: TileIndex) -> u32 {
        crate::math::delta(self.tile_x(a), self.tile_x(b))
            .max(crate::math::delta(self.tile_y(a), self.tile_y(b)))
    }
    /// `TileIndexToTileIndexDiffC`: the unsigned coordinate differences
    /// `TileX(a) - TileX(b)` and `TileY(a) - TileY(b)`, narrowed to `int16_t`.
    #[must_use]
    #[inline]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "original TileIndexDiffC int16_t member assignment"
    )]
    pub fn tile_index_to_tile_index_diff_c(
        self,
        tile_a: crate::tile_type::TileIndex,
        tile_b: crate::tile_type::TileIndex,
    ) -> crate::map_type::TileIndexDiffC {
        crate::map_type::TileIndexDiffC {
            x: self.tile_x(tile_a).wrapping_sub(self.tile_x(tile_b)) as i16,
            y: self.tile_y(tile_a).wrapping_sub(self.tile_y(tile_b)) as i16,
        }
    }
    /// `TileDiffXY`: calculate a tile offset; the coordinates can be negative.
    #[must_use]
    #[inline]
    pub fn diff(self, x: i32, y: i32) -> TileIndexDiff {
        // Multiplication gives much better optimization on MSVC than shifting.
        // 0 << shift is not optimized to 0 properly.
        // Typically x and y are constants, so this does not result
        // in any actual multiplication in the assembly code.
        y.cast_unsigned()
            .wrapping_mul(self.size_x())
            .wrapping_add(x.cast_unsigned())
            .cast_signed()
    }
    /// `TileOffsByAxis`: convert an `Axis` to the tile offset in southern
    /// direction (SW or SE).
    #[must_use]
    #[inline]
    pub fn offs_by_axis(self, axis: Axis) -> TileIndexDiff {
        native_assert!(crate::direction_func::is_valid_axis(axis));
        self.to_tile_index_diff(TILEOFFS_BY_AXIS[usize::from(axis.to_underlying())])
    }
    /// `DiagdirBetweenTiles`: direction from `from` towards `to`, or invalid
    /// when the tiles do not lie on an axis.
    #[must_use]
    #[allow(clippy::cast_possible_wrap)]
    pub fn diagdir_between_tiles(self, from: TileIndex, to: TileIndex) -> DiagDirection {
        let dx = (self.tile_x(to) as i32).wrapping_sub(self.tile_x(from) as i32);
        let dy = (self.tile_y(to) as i32).wrapping_sub(self.tile_y(from) as i32);
        if dx == 0 {
            if dy == 0 {
                return DiagDirection::INVALID_DIAGDIR;
            }
            return if dy < 0 {
                DiagDirection::DIAGDIR_NW
            } else {
                DiagDirection::DIAGDIR_SE
            };
        }
        if dy != 0 {
            return DiagDirection::INVALID_DIAGDIR;
        }
        if dx < 0 {
            DiagDirection::DIAGDIR_NE
        } else {
            DiagDirection::DIAGDIR_SW
        }
    }
    /// `DistanceFromEdge`: gets the distance to the edge of the map. Returns
    /// the distance to the nearest edge of the map, in any direction.
    #[must_use]
    pub fn distance_from_edge(self, tile: TileIndex, size_y: u32) -> u32 {
        let xl = self.tile_x(tile);
        let yl = self.tile_y(tile);
        let xh = self.max_x().wrapping_sub(xl);
        let yh = Self::max_y(size_y).wrapping_sub(yl);
        xl.min(yl).min(xh.min(yh))
    }
    /// `DistanceSquare`: gets the 'Square' distance between the two given tiles.
    /// The 'Square' distance is the sum of the squares of the x and y
    /// distances; `sqrt` of it would be the Euclidean distance.
    #[must_use]
    #[inline]
    pub fn distance_square(self, t0: TileIndex, t1: TileIndex) -> u32 {
        let dx = self.tile_x(t0).wrapping_sub(self.tile_x(t1)).cast_signed();
        let dy = self.tile_y(t0).wrapping_sub(self.tile_y(t1)).cast_signed();
        (dx * dx + dy * dy).cast_unsigned()
    }
    /// `TileAdd`: native `_DEBUG` reconstructs coordinates before its three
    /// assertions; every other native configuration adds the unsigned offset.
    #[must_use]
    #[inline]
    pub fn tile_add(self, tile: TileIndex, offset: TileIndexDiff) -> TileIndex {
        #[cfg(any(feature = "native-debug", test))]
        if native_debug() && !self.log_y.is_null() {
            return self.tile_add_debug(tile, offset);
        }
        // Only the `_DEBUG` reconstruction reads the dimensions.
        let _ = self;
        tile + offset
    }
    /// The `_DEBUG` body of `TileAdd` (`map.cpp`). The check is the native
    /// `assert`, so a build without assertions evaluates nothing observable.
    #[cfg(any(feature = "native-debug", test))]
    #[cold]
    #[inline(never)]
    fn tile_add_debug(self, tile: TileIndex, offset: TileIndexDiff) -> TileIndex {
        let size_x = self.size_x();
        let mut dx = (offset.cast_unsigned() & self.max_x()).cast_signed();
        if dx >= size_x.cast_signed() / 2 {
            dx = dx.wrapping_sub(size_x.cast_signed());
        }
        let dy = offset.wrapping_sub(dx) / size_x.cast_signed();
        let x = self.tile_x(tile).wrapping_add_signed(dx);
        let y = self.tile_y(tile).wrapping_add_signed(dy);

        native_check!(x < size_x);
        // SAFETY: Native contexts retain the canonical Map::log_y address;
        // no reset/load/mutex yield occurs in this entry. Map dimensions are
        // powers of two, even when the reader has an empty allocation.
        let size_y = 1_u32 << unsafe { self.log_y.read() };
        native_check!(y < size_y);
        // The original WrapToMap observes the map mask at this assertion.
        let size_y = 1_u32 << unsafe { self.log_y.read() };
        native_check!(self.tile_xy(x, y) == self.wrap_to_map(tile + offset, size_y));
        self.tile_xy(x, y)
    }
    /// `TileAddXY`: adds a given offset of x and y to a tile.
    #[must_use]
    #[inline]
    pub fn tile_add_xy(self, tile: TileIndex, x: i32, y: i32) -> TileIndex {
        self.tile_add(tile, self.diff(x, y))
    }
    /// `ToTileIndexDiff`: return the offset between two tiles from a
    /// `TileIndexDiffC` struct.
    #[must_use]
    #[inline]
    pub fn to_tile_index_diff(self, tidc: TileIndexDiffC) -> TileIndexDiff {
        self.diff(i32::from(tidc.x), i32::from(tidc.y))
    }
    /// `TileOffsByDiagDir`: convert a `DiagDirection` to a `TileIndexDiff`.
    #[must_use]
    #[inline]
    pub fn tile_offs_by_diag_dir(self, dir: DiagDirection) -> TileIndexDiff {
        self.to_tile_index_diff(tile_index_diff_c_by_diag_dir(dir))
    }
    /// `TileOffsByDir`: convert a `Direction` to a `TileIndexDiff`.
    #[must_use]
    #[inline]
    pub fn tile_offs_by_dir(self, dir: Direction) -> TileIndexDiff {
        self.to_tile_index_diff(tile_index_diff_c_by_dir(dir))
    }
    /// `TileAddByDir`: adds a `Direction` to a tile.
    #[must_use]
    #[inline]
    pub fn tile_add_by_dir(self, tile: TileIndex, dir: Direction) -> TileIndex {
        let offset = self.tile_offs_by_dir(dir);
        self.tile_add(tile, offset)
    }
    /// `TileAddByDiagDir`: adds a `DiagDirection` to a tile.
    #[must_use]
    #[inline]
    pub fn tile_add_by_diag_dir(self, tile: TileIndex, dir: DiagDirection) -> TileIndex {
        let offset = self.tile_offs_by_diag_dir(dir);
        self.tile_add(tile, offset)
    }
    /// `AddTileIndexDiffCWrap(tile, TileIndexDiffCByDiagDir(dir))`.
    /// Unlike `TileAddWrap`, this includes `MP_VOID` edge tiles.
    #[must_use]
    #[inline]
    pub fn add_diff_c_wrap(self, tile: TileIndex, dir: DiagDirection, size_y: u32) -> TileIndex {
        let diff = tile_index_diff_c_by_diag_dir(dir);
        self.add_tile_index_diff_c_wrap(tile, diff, size_y)
    }
}

/// `_tileoffs_by_axis`: southern (SW/SE) coordinate offset for each axis.
const TILEOFFS_BY_AXIS: [TileIndexDiffC; Axis::AXIS_END.to_underlying() as usize] = [
    TileIndexDiffC { x: 1, y: 0 }, // AXIS_X
    TileIndexDiffC { x: 0, y: 1 }, // AXIS_Y
];
/// `_tileoffs_by_diagdir`: `TileIndexDiffC` for each `DiagDirection`.
const TILEOFFS_BY_DIAGDIR: [TileIndexDiffC; DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
    TileIndexDiffC { x: -1, y: 0 }, // DIAGDIR_NE
    TileIndexDiffC { x: 0, y: 1 },  // DIAGDIR_SE
    TileIndexDiffC { x: 1, y: 0 },  // DIAGDIR_SW
    TileIndexDiffC { x: 0, y: -1 }, // DIAGDIR_NW
];
/// `_tileoffs_by_dir`: `TileIndexDiffC` for each `Direction`.
const TILEOFFS_BY_DIR: [TileIndexDiffC; Direction::DIR_END.to_underlying() as usize] = [
    TileIndexDiffC { x: -1, y: -1 }, // DIR_N
    TileIndexDiffC { x: -1, y: 0 },  // DIR_NE
    TileIndexDiffC { x: -1, y: 1 },  // DIR_E
    TileIndexDiffC { x: 0, y: 1 },   // DIR_SE
    TileIndexDiffC { x: 1, y: 1 },   // DIR_S
    TileIndexDiffC { x: 1, y: 0 },   // DIR_SW
    TileIndexDiffC { x: 1, y: -1 },  // DIR_W
    TileIndexDiffC { x: 0, y: -1 },  // DIR_NW
];
/// `TileIndexDiffCByDiagDir`: returns the `TileIndexDiffC` offset from a
/// `DiagDirection`.
#[must_use]
#[inline]
pub fn tile_index_diff_c_by_diag_dir(dir: DiagDirection) -> TileIndexDiffC {
    native_assert!(crate::direction_func::is_valid_diag_direction(dir));
    TILEOFFS_BY_DIAGDIR[usize::from(dir.to_underlying())]
}
/// `TileIndexDiffCByDir`: returns the `TileIndexDiffC` offset from a `Direction`.
#[must_use]
#[inline]
pub fn tile_index_diff_c_by_dir(dir: Direction) -> TileIndexDiffC {
    native_assert!(crate::direction_func::is_valid_direction(dir));
    TILEOFFS_BY_DIR[usize::from(dir.to_underlying())]
}

/// Addresses of the canonical `Tile` and `Map` statics; entries load them instead
/// of calling. Each array static is a `std::unique_ptr` whose representation is
/// its array pointer (asserted by `OpenTTDNativeTileTypeAccess`).
#[repr(C)]
pub struct MapStatics {
    /// `Tile::base_tiles`.
    pub base: *const *const BaseTileLayout,
    /// `Tile::extended_tiles`.
    pub extended: *const *const ExtendedTileLayout,
    /// `Map::size`.
    pub size: *const u32,
    /// `Map::log_x`.
    pub log_x: *const u32,
    /// `Map::log_y`, including its pre-allocation zero value.
    pub log_y: *const u32,
    /// Native assert policy of the C++ build.
    pub assertions: bool,
}
impl MapStatics {
    /// Capture the map width (and, for native `_DEBUG`, the height's address)
    /// from the canonical metadata.
    /// # Safety
    /// `log_x` is readable now; `log_y` stays readable throughout this context.
    /// Native map accesses are serialized and each use excludes reset/load/mutex yield.
    #[inline]
    pub(crate) unsafe fn dimensions(&self) -> Map {
        Map {
            log_x: unsafe { self.log_x.read() },
            #[cfg(any(feature = "native-debug", test))]
            log_y: self.log_y,
        }
    }

    /// Load the allocation and dimensions current at this observation point.
    /// # Safety
    /// Every address is live; the loads are serialized with `Map::Allocate`.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) unsafe fn load(&self) -> (TileTypeAllocation, Map) {
        unsafe {
            (
                TileTypeAllocation {
                    base: self.base.read(),
                    extended: self.extended.read(),
                    count: self.size.read(),
                    assertions: self.assertions,
                },
                self.dimensions(),
            )
        }
    }
}

/// Allocation descriptor loaded once by an audited native entry, with the
/// provenance of the full canonical allocation.
#[derive(Clone, Copy)]
pub struct TileTypeAllocation {
    /// Canonical base array; null only together with a zero count.
    pub base: *const BaseTileLayout,
    /// Canonical extended array from the same native allocation.
    pub extended: *const ExtendedTileLayout,
    /// Actual native `Map::Size()` at acquisition, not a copied tile snapshot;
    /// zero is an empty allocation, from which no tile field is read.
    pub count: u32,
    /// Native assert policy of the C++ build.
    pub assertions: bool,
}

/// Data stored per tile, together with `ExtendedTileLayout`.
/// See the original `docs/landscape.html` for the exact meaning of the members.
/// This layout-only shell supplies native stride/ABI metadata. Never create a
/// reference, or read or copy a value of this type.
#[repr(C)]
#[allow(missing_docs)]
pub struct BaseTileLayout {
    /// The type (bits 4..7), bridges (2..3), rainforest/desert (0..1).
    pub kind: u8,
    /// The height of the northern corner.
    pub height: u8,
    /// Primarily used for indices to towns, industries and stations.
    pub m2: u16,
    /// Primarily used for ownership information.
    pub m1: u8,
    /// General purpose.
    pub m3: u8,
    /// General purpose.
    pub m4: u8,
    /// General purpose.
    pub m5: u8,
}

/// Data stored per tile, together with `BaseTileLayout`.
/// See the original `docs/landscape.html` for the exact meaning of the members.
/// This native layout supplies stride/ABI metadata only; never read a whole
/// value or form a reference.
#[repr(C)]
#[allow(missing_docs)]
pub struct ExtendedTileLayout {
    /// General purpose.
    pub m6: u8,
    /// Primarily used for `NewGRF` support.
    pub m7: u8,
    /// General purpose.
    pub m8: u16,
}

/// One shared reader over the audited entry-resolved raw backend.
/// No clone/copy implementation: allocation validity covers this entry-local
/// reader's entire lifetime. No map reference or slice is ever formed.
pub(crate) struct TileTypeAccess {
    allocation: TileTypeAllocation,
    /// Whether this reader reports a failed source assertion through the native policy.
    /// A reader that does not reports nothing, and its failed check yields `None` for the
    /// caller to probe or retry.
    reports: bool,
}
// The constructor's provenance/serialization contract covers each initialized
// scalar; every load ends before any call and native aliases remain legal.
macro_rules! map_fields {
    ($array:ident: $layout:ty => $($field:ident: $scalar:ty),*) => {$ (
        #[allow(clippy::inline_always)]
    #[inline(always)]
        pub(crate) fn $field(&self, tile: TileIndex) -> Option<$scalar> {
            Some(self.fields(tile)?.$field())
        }
    )*};
}
/// `Tile`: wrapper for access to the map data of a single tile, expected to be
/// optimized away except when optimizations are disabled.
/// Field addresses follow the header getter's backend and source checks. The
/// borrow keeps allocation metadata live; scalars are loaded afresh, never
/// copied or referenced as a tile record. Field meanings are in the original
/// `docs/landscape.html`.
#[derive(Clone, Copy)]
pub(crate) struct TileFields<'a> {
    base: *const BaseTileLayout,
    extended: *const ExtendedTileLayout,
    _metadata: std::marker::PhantomData<&'a TileTypeAccess>,
}
macro_rules! tile_fields {
    ($array:ident => $($field:ident: $scalar:ty),*) => {$ (
        #[allow(clippy::inline_always)]
        #[inline(always)]
        pub(crate) fn $field(&self) -> $scalar {
            // SAFETY: The getter's boundary proves the field's readable storage;
            // native aliases may mutate it between these field-sized loads.
            unsafe { std::ptr::addr_of!((*self.$array).$field).read() }
        }
    )*};
}
impl TileFields<'_> {
    tile_fields! { base => kind: u8, height: u8, m1: u8, m2: u16, m3: u8, m4: u8, m5: u8 }
    tile_fields! { extended => m6: u8, m7: u8, m8: u16 }
}

// Stores write one scalar of the canonical allocation, whose native owner is mutable.
macro_rules! map_stores {
    ($array:ident: $layout:ty => $($setter:ident . $field:ident: $scalar:ty),*) => {$ (
        #[inline]
        pub(crate) fn $setter(&self, tile: TileIndex, value: $scalar) -> Option<()> {
            self.available(tile)?;
            // SAFETY: Live allocation under the entry contract, one scalar only.
            unsafe { std::ptr::addr_of_mut!((*self.allocation.$array.cast_mut().add(tile.base() as usize)).$field).write(value) };
            Some(())
        }
    )*};
}
impl TileTypeAccess {
    /// Resolve the audited allocation once, retaining only descriptor metadata.
    /// # Safety
    /// A nonzero count needs both canonical pointers with provenance for `count` live,
    /// initialized base/extended tiles, within `isize::MAX`, until this reader is dropped. Map
    /// reset and game-state-mutex yield are excluded throughout the entry. Each
    /// read must be serialized with native writes; native aliases are permitted.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) unsafe fn raw(allocation: TileTypeAllocation) -> Self {
        Self {
            allocation,
            reports: false,
        }
    }

    /// Read the original high nibble at this observation point. Checked failures
    /// go through the native accessor; asserts-off reads add no range rejection.
    /// No game reads without storage: an empty allocation, or a tile off the map
    /// under assertions by a reader that does not report, panics as `World::byte` does. A
    /// reader that may not report reads through `World::kind`, which retries as a
    /// reporting reader where the shared table has a movement table.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn read(&self, tile: TileIndex) -> TileType {
        crate::tile_map::get_tile_type(self, tile).expect("live map scalar")
    }
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn field_addresses(&self, tile: TileIndex) -> TileFields<'_> {
        TileFields {
            base: self.allocation.base.wrapping_add(tile.base() as usize),
            extended: self.allocation.extended.wrapping_add(tile.base() as usize),
            _metadata: std::marker::PhantomData,
        }
    }
    /// Raw Tile fields have no source assertions; an empty allocation gives None.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn fields(&self, tile: TileIndex) -> Option<TileFields<'_>> {
        self.available(tile)?;
        Some(self.field_addresses(tile))
    }

    /// Raw backend availability; assertion-disabled builds add no range rejection.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn available(&self, tile: TileIndex) -> Option<()> {
        if tile < self.allocation.count {
            return Some(());
        }
        // An empty allocation has no storage to read through.
        if self.allocation.count == 0 {
            return None;
        }
        (!self.assertions() || self.reports).then_some(())
    }
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn assertions(&self) -> bool {
        self.allocation.assertions
    }
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn count(&self) -> u32 {
        self.allocation.count
    }
    /// Probe source preconditions without the native assertion; the caller handles a failed
    /// predicate through native assertions or an existing typed fallback.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn without_native_assert(&self) -> Self {
        Self {
            allocation: self.allocation,
            reports: false,
        }
    }

    /// Retry a header helper as a reporting reader, so that each failed source assertion
    /// reports through the native policy. Raw Tile field accessors themselves have no range
    /// assertions.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn with_native_assert<T>(&self, read: impl FnOnce(&Self) -> T) -> T {
        read(&Self {
            allocation: self.allocation,
            reports: true,
        })
    }
    /// The check of `native_check!(in reader, …)`: under assertions a failed `holds`
    /// reports `site` where this reader reports, and yields `None` where it does not.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn report(&self, holds: bool, site: &'static Site) -> Option<()> {
        if self.assertions() && !holds {
            if !self.reports {
                return None;
            }
            crate::services_assert::failed(site);
        }
        Some(())
    }
    /// A failed bounds requirement at the requiring helper's `location`. Returning fixture
    /// policies resume after the exact failed source assertion.
    #[cold]
    #[inline(never)]
    fn failed_range(&self, location: &'static Location<'static>) -> Option<()> {
        if !self.reports {
            return None;
        }
        crate::services_assert::failed_at("tile < self.count()", location);
        Some(())
    }
    /// A failed tile type requirement at the requiring helper's `location`.
    #[cold]
    #[inline(never)]
    fn failed_type(&self, location: &'static Location<'static>) -> Option<()> {
        if !self.reports {
            return None;
        }
        crate::services_assert::failed_at(
            "crate::tile_map::get_tile_type_from_fields(&fields) == kind",
            location,
        );
        Some(())
    }
    /// The explicit bounds assertion in `GetTileType` and `TileHeight`, reported at the
    /// helper that required the tile.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    #[track_caller]
    pub(crate) fn require_range(&self, tile: TileIndex) -> Option<TileFields<'_>> {
        // A successful source bounds check also proves a nonempty backend.
        if tile < self.count() {
            return Some(self.field_addresses(tile));
        }
        self.outside_range(tile, Location::caller())
    }
    /// The tile type assertion of a typed accessor (`IsTileType(t, kind)`), after its
    /// bounds assertion, reported at the helper that required the tile.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    #[track_caller]
    pub(crate) fn require_type(&self, tile: TileIndex, kind: TileType) -> Option<TileFields<'_>> {
        let fields = self.require_range(tile)?;
        if self.assertions() && crate::tile_map::get_tile_type_from_fields(&fields) != kind {
            self.failed_type(Location::caller())?;
        }
        Some(fields)
    }
    // An empty allocation has no storage to read through. A real out-of-range
    // tile keeps the original assertion policy, including continued reads when assertions
    // are disabled or the native policy returns.
    #[cold]
    #[inline(never)]
    fn outside_range(
        &self,
        tile: TileIndex,
        location: &'static Location<'static>,
    ) -> Option<TileFields<'_>> {
        if self.count() == 0 {
            return None;
        }
        if self.assertions() {
            self.failed_range(location)?;
        }
        Some(self.field_addresses(tile))
    }
    /// Field-sized stores under the same serialized allocation contract as reads.
    pub(crate) fn set_m3(&self, tile: TileIndex, value: u8) -> Option<()> {
        self.available(tile)?;
        unsafe {
            std::ptr::addr_of!((*self.allocation.base.add(tile.base() as usize)).m3)
                .cast_mut()
                .write(value);
        }
        Some(())
    }
    pub(crate) fn set_m8(&self, tile: TileIndex, value: u16) -> Option<()> {
        self.available(tile)?;
        unsafe {
            std::ptr::addr_of!((*self.allocation.extended.add(tile.base() as usize)).m8)
                .cast_mut()
                .write(value);
        }
        Some(())
    }
    // Named, field-sized loads. No Rust reference or record value is formed.
    map_fields! { base: BaseTileLayout => kind: u8, m1: u8, m2: u16, m3: u8, m4: u8, m5: u8 }
    map_fields! { extended: ExtendedTileLayout => m6: u8, m7: u8, m8: u16 }
    map_stores! { base: BaseTileLayout => set_kind.kind: u8, set_height.height: u8, set_m1.m1: u8, set_m2.m2: u16, set_m4.m4: u8, set_m5.m5: u8 }
    map_stores! { extended: ExtendedTileLayout => set_m6.m6: u8, set_m7.m7: u8 }
}

/// Entry-local canonical map descriptor. Reads and writes remain field-sized and end before calls.
pub(crate) struct World<'a> {
    pub types: TileTypeAccess,
    pub shared: &'a crate::services::Services,
    pub dimensions: Map,
}
impl<'a> World<'a> {
    /// Load the canonical descriptor and `Map::LogX()` at entry, without a call.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn new(shared: &'a crate::services::Services) -> Self {
        // SAFETY: Game-loop and command entries exclude map reset/load/mutex yield;
        // the shared table's statics address the canonical native map.
        let (allocation, dimensions) = unsafe { (*shared.map).load() };
        // SAFETY: Same entry contract; the allocation was loaded at this entry.
        let mut types = unsafe { TileTypeAccess::raw(allocation) };
        // Each failed precondition reports once, as the inline accessor does, so helpers
        // check a tile once rather than retry through it. A fixture table with no movement
        // table has no reporting reader.
        types.reports = !shared.movement.is_null();
        Self {
            types,
            shared,
            dimensions,
        }
    }
    /// Whether the native build asserts: the policy of `native_assert!(world.assertions() => …)`.
    #[inline]
    pub(crate) fn assertions(&self) -> bool {
        self.types.assertions()
    }
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn kind(&self, t: TileIndex) -> TileType {
        match crate::tile_map::get_tile_type(&self.types, t) {
            Some(kind) => kind,
            None => self.kind_through_native_assert(t),
        }
    }
    /// A reader that does not report retries as a reporting one, so a tile off the map fails
    /// `GetTileType`'s native assertion, as `World::asserted` does for every other field.
    /// Kept out of line: the tile loop reads a type for every tile it visits.
    #[cold]
    #[inline(never)]
    fn kind_through_native_assert(&self, t: TileIndex) -> TileType {
        // A fixture with no movement table has no reporting reader to retry with, as
        // `World::new` allows.
        (!self.shared.movement.is_null())
            .then(|| {
                self.types
                    .with_native_assert(|m| crate::tile_map::get_tile_type(m, t))
            })
            .flatten()
            .expect("live map scalar")
    }
    /// `Map::SizeY()`, derived from the descriptor's tile count.
    #[inline]
    pub(crate) fn size_y(&self) -> u32 {
        self.types.count() / self.dimensions.size_x()
    }
    /// `TileVirtXYClampedToMap` (`map.cpp`): get a tile from the virtual XY-coordinate,
    /// clamped to the map; each `Clamp<int>` keeps its native assertion.
    #[allow(
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "TileVirtXYClampedToMap's static_cast<int>(TILE_SIZE), Map::MaxY() and Map::MaxX() as int and static_cast<uint> of each clamp"
    )]
    pub(crate) fn tile_virt_xy_clamped_to_map(&self, x: i32, y: i32) -> TileIndex {
        let tile_size = crate::tile_type::TILE_SIZE as i32;
        let ty = crate::math::clamp(y / tile_size, 0, Map::max_y(self.size_y()) as i32);
        let tx = crate::math::clamp(x / tile_size, 0, self.dimensions.max_x() as i32);
        TileIndex::from_base(((ty as u32) << self.dimensions.log_x).wrapping_add(tx as u32))
    }
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn byte(value: Option<u8>) -> u8 {
        value.expect("live map scalar")
    }
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn word(value: Option<u16>) -> u16 {
        value.expect("live map scalar")
    }
}

/// Thread-local stand-ins for the canonical statics; a test sets them before an entry.
#[cfg(test)]
pub(crate) mod fixture {
    use super::{BaseTileLayout, ExtendedTileLayout, MapStatics, TileTypeAllocation};
    use std::cell::{Cell, RefCell};
    thread_local! {
        static BASE: Cell<*const BaseTileLayout> = const { Cell::new(std::ptr::null()) };
        static EXTENDED: Cell<*const ExtendedTileLayout> = const { Cell::new(std::ptr::null()) };
        static SIZE: Cell<u32> = const { Cell::new(0) };
        static LOG_X: Cell<u32> = const { Cell::new(0) };
        static LOG_Y: Cell<u32> = const { Cell::new(0) };
        static STATICS: Cell<MapStatics> = Cell::new(MapStatics {
            base: BASE.with(Cell::as_ptr),
            extended: EXTENDED.with(Cell::as_ptr),
            size: SIZE.with(Cell::as_ptr),
            log_x: LOG_X.with(Cell::as_ptr),
            log_y: LOG_Y.with(Cell::as_ptr),
            assertions: true,
        });
        static NEXT_ID: Cell<u64> = const { Cell::new(1) };
        static ACTIVE: RefCell<Vec<ActiveFrame>> = const { RefCell::new(Vec::new()) };
    }
    /// This thread's statics, valid for the thread's lifetime.
    pub(crate) fn statics() -> *const MapStatics {
        STATICS.with(Cell::as_ptr)
    }
    /// Install an allocation and `Map::LogX()` for the next entries on this thread.
    pub(crate) fn set(allocation: TileTypeAllocation, log_x: u32) {
        BASE.set(allocation.base);
        EXTENDED.set(allocation.extended);
        SIZE.set(allocation.count);
        LOG_X.set(log_x);
        LOG_Y.set(if allocation.count == 0 {
            0
        } else {
            allocation.count.trailing_zeros() - log_x
        });
        STATICS.with(|s| {
            // SAFETY: Thread-local cell; no reference to it is live.
            unsafe { (*s.as_ptr()).assertions = allocation.assertions };
        });
    }
    /// Replace `Map::LogX()` and `Map::LogY()`, keeping the installed allocation.
    pub(crate) fn set_dimensions(log_x: u32, log_y: u32) {
        LOG_X.set(log_x);
        LOG_Y.set(log_y);
    }

    struct Snapshot {
        allocation: TileTypeAllocation,
        log_x: u32,
        log_y: u32,
    }

    impl Snapshot {
        const EMPTY: Self = Self {
            allocation: TileTypeAllocation {
                base: std::ptr::null(),
                extended: std::ptr::null(),
                count: 0,
                assertions: true,
            },
            log_x: 0,
            log_y: 0,
        };
    }

    struct ActiveFrame {
        id: u64,
        allocation: TileTypeAllocation,
        log_x: u32,
        log_y: u32,
        /// Non-`TestMap` snapshot installed before this fixture, if any.
        previous_external: Option<Snapshot>,
    }

    /// Process-lifetime storage for `Map::log_y` addresses handed out by `TestMap::with_world`.
    static LOG_VALUES: [u32; 32] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31,
    ];

    fn snapshot() -> Snapshot {
        let assertions = STATICS.with(|s| {
            // SAFETY: Thread-local cell; no reference to it is live.
            unsafe { (*s.as_ptr()).assertions }
        });
        Snapshot {
            allocation: TileTypeAllocation {
                base: BASE.get(),
                extended: EXTENDED.get(),
                count: SIZE.get(),
                assertions,
            },
            log_x: LOG_X.get(),
            log_y: LOG_Y.get(),
        }
    }

    /// Owned in-memory tile map installed into this thread's map fixture for a test,
    /// restoring the previous live fixture on drop (no `Box::leak` required).
    ///
    /// Keeps its tile arrays in raw-pointer ownership until `Drop` so moving `TestMap`
    /// or reading tiles through `with_world()` or the thread-local fixture never violates
    /// `Box` aliasing. `Services::map` stays bound to thread-lifetime [`statics`], so
    /// copying [`crate::services::Services`] cannot outlive a freed header. Tile setup
    /// methods perform field-sized raw stores through [`super::TileTypeAccess`] rather
    /// than handing out `&mut BaseTileLayout` / `&mut ExtendedTileLayout` references.
    pub(crate) struct TestMap {
        id: u64,
        base: *mut [BaseTileLayout],
        extended: *mut [ExtendedTileLayout],
        allocation: TileTypeAllocation,
        log_x: u32,
        log_y: u32,
        shared: crate::services::Services,
    }

    #[deny(unsafe_code)]
    impl TestMap {
        /// Allocate a zeroed `2^log_x x 2^log_y` map (`MP_CLEAR` tiles) with map assertions
        /// enabled and bind this thread's map fixture to it until dropped.
        #[must_use]
        pub(crate) fn new(log_x: u32, log_y: u32) -> Self {
            Self::with_assertions(log_x, log_y, true)
        }

        /// Allocate a zeroed `2^log_x x 2^log_y` map (`MP_CLEAR` tiles) with the requested
        /// map-assertion mode and bind this thread's map fixture to it until dropped.
        #[must_use]
        pub(crate) fn with_assertions(log_x: u32, log_y: u32, assertions: bool) -> Self {
            assert!(
                log_x.checked_add(log_y).is_some_and(|bits| bits < 32),
                "test map size overflows u32"
            );
            let count = 1_usize << (log_x + log_y);
            let count_u32 = u32::try_from(count).expect("test map fits in u32");
            let base: Box<[BaseTileLayout]> = (0..count)
                .map(|_| BaseTileLayout {
                    kind: 0,
                    height: 0,
                    m2: 0,
                    m1: 0,
                    m3: 0,
                    m4: 0,
                    m5: 0,
                })
                .collect();
            let extended: Box<[ExtendedTileLayout]> = (0..count)
                .map(|_| ExtendedTileLayout {
                    m6: 0,
                    m7: 0,
                    m8: 0,
                })
                .collect();
            let base = Box::into_raw(base);
            let extended = Box::into_raw(extended);
            let base_ptr = base.cast::<BaseTileLayout>().cast_const();
            let extended_ptr = extended.cast::<ExtendedTileLayout>().cast_const();
            let allocation = TileTypeAllocation {
                base: base_ptr,
                extended: extended_ptr,
                count: count_u32,
                assertions,
            };
            let id = NEXT_ID.get();
            NEXT_ID.set(id.checked_add(1).expect("TestMap id overflow"));
            let current = snapshot();
            ACTIVE.with_borrow_mut(|stack| {
                let is_live_test_map = stack.iter().any(|frame| {
                    frame.allocation.base == current.allocation.base
                        || frame.allocation.extended == current.allocation.extended
                });
                stack.push(ActiveFrame {
                    id,
                    allocation,
                    log_x,
                    log_y,
                    previous_external: (!is_live_test_map).then_some(current),
                });
            });
            set(allocation, log_x);
            set_dimensions(log_x, log_y);
            Self {
                id,
                base,
                extended,
                allocation,
                log_x,
                log_y,
                shared: crate::services::Services {
                    map: statics(),
                    ..crate::test_tables::SHARED
                },
            }
        }

        /// Customize the map's [`crate::services::Services`] table before querying tiles.
        ///
        /// Keeps `Services::map` bound to thread-lifetime [`statics`].
        #[must_use]
        pub(crate) fn with_shared(
            mut self,
            configure: impl FnOnce(&mut crate::services::Services),
        ) -> Self {
            configure(&mut self.shared);
            self.shared.map = statics();
            self
        }

        /// Raw mutable pointer to the tile base array, valid until this `TestMap` is dropped.
        #[must_use]
        pub(crate) const fn base_mut_ptr(&self) -> *mut BaseTileLayout {
            self.base.cast::<BaseTileLayout>()
        }

        /// Set a tile's raw `kind` byte (`type` in bits 4..7, bridges/tropic in bits 0..3).
        pub(crate) fn set_kind(&mut self, tile: crate::tile_type::TileIndex, value: u8) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_kind(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's northern corner height (`BaseTileLayout::height`).
        pub(crate) fn set_height(&mut self, tile: crate::tile_type::TileIndex, value: u8) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_height(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `m2` field (`BaseTileLayout::m2`).
        pub(crate) fn set_m2(&mut self, tile: crate::tile_type::TileIndex, value: u16) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_m2(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `m3` field (`BaseTileLayout::m3`).
        pub(crate) fn set_m3(&mut self, tile: crate::tile_type::TileIndex, value: u8) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_m3(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `m4` field (`BaseTileLayout::m4`).
        pub(crate) fn set_m4(&mut self, tile: crate::tile_type::TileIndex, value: u8) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_m4(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `m5` field (`BaseTileLayout::m5`).
        pub(crate) fn set_m5(&mut self, tile: crate::tile_type::TileIndex, value: u8) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_m5(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `m7` field (`ExtendedTileLayout::m7`).
        pub(crate) fn set_m7(&mut self, tile: crate::tile_type::TileIndex, value: u8) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_m7(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `m8` field (`ExtendedTileLayout::m8`).
        pub(crate) fn set_m8(&mut self, tile: crate::tile_type::TileIndex, value: u16) {
            assert!(
                tile.base() < self.allocation.count,
                "tile index out of bounds"
            );
            self.with_world(|w| w.types.set_m8(tile, value))
                .expect("in-bounds test map tile");
        }

        /// Set a tile's `TileType` (bits 4..7 of `BaseTileLayout::kind`), clearing lower bits.
        pub(crate) fn set_tile_type(
            &mut self,
            tile: crate::tile_type::TileIndex,
            kind: crate::tile_type::TileType,
        ) {
            self.set_kind(tile, kind.to_underlying() << 4);
        }

        /// Set every tile's `TileType` (bits 4..7 of `BaseTileLayout::kind`), clearing lower bits.
        pub(crate) fn fill_tile_type(&mut self, kind: crate::tile_type::TileType) {
            let packed = kind.to_underlying() << 4;
            let count = self.allocation.count;
            self.with_world(|w| {
                for tile in 0..count {
                    w.types
                        .set_kind(crate::tile_type::TileIndex::from_base(tile), packed)
                        .expect("in-bounds test map tile");
                }
            });
        }

        /// This map's service table (`Services::map` addresses thread-lifetime [`statics`]).
        pub(crate) fn shared(&self) -> &crate::services::Services {
            &self.shared
        }

        /// Run `f` with a [`super::World`] backed directly by this `TestMap`'s own tiles
        /// and static dimension metadata, independent of any nested fixture currently
        /// installed in thread-local `STATICS`.
        #[expect(
            unsafe_code,
            reason = "builds an entry-scoped TileTypeAccess over this live TestMap's owned tile slices"
        )]
        pub(crate) fn with_world<R>(&self, f: impl FnOnce(&super::World<'_>) -> R) -> R {
            // SAFETY: `self.allocation` addresses `self.base`/`self.extended` (`count` initialized
            // tiles), which remain live for the entire `&self` borrow of this synchronous call.
            let mut types = unsafe { super::TileTypeAccess::raw(self.allocation) };
            types.reports = !self.shared.movement.is_null();
            let world = super::World {
                types,
                shared: &self.shared,
                dimensions: super::Map {
                    log_x: self.log_x,
                    log_y: &raw const LOG_VALUES[usize::try_from(self.log_y).expect("log_y < 32")],
                },
            };
            f(&world)
        }
    }

    #[deny(unsafe_code)]
    impl Drop for TestMap {
        #[expect(
            unsafe_code,
            reason = "reclaims Box::into_raw tile slices after unlinking from active fixtures"
        )]
        fn drop(&mut self) {
            let base_ptr = self.base.cast::<BaseTileLayout>().cast_const();
            let extended_ptr = self.extended.cast::<ExtendedTileLayout>().cast_const();
            let restore = ACTIVE.with_borrow_mut(|stack| {
                let pos = stack
                    .iter()
                    .rposition(|frame| frame.id == self.id)
                    .expect("live TestMap registered on thread-local fixture stack");
                let mut frame = stack.remove(pos);
                for other in stack.iter_mut() {
                    if other.previous_external.as_ref().is_some_and(|ext| {
                        ext.allocation.base == base_ptr || ext.allocation.extended == extended_ptr
                    }) {
                        other.previous_external = None;
                    }
                }
                let currently_bound = BASE.get() == base_ptr || EXTENDED.get() == extended_ptr;
                if pos < stack.len() {
                    if frame.previous_external.is_some() && stack[pos].previous_external.is_none() {
                        stack[pos].previous_external = frame.previous_external.take();
                    }
                    currently_bound.then(|| {
                        let top = stack.last().expect("pos < stack.len() implies non-empty");
                        Snapshot {
                            allocation: top.allocation,
                            log_x: top.log_x,
                            log_y: top.log_y,
                        }
                    })
                } else {
                    currently_bound.then(|| {
                        frame.previous_external.unwrap_or_else(|| {
                            stack.last().map_or(Snapshot::EMPTY, |below| Snapshot {
                                allocation: below.allocation,
                                log_x: below.log_x,
                                log_y: below.log_y,
                            })
                        })
                    })
                }
            });
            if let Some(prev) = restore {
                set(prev.allocation, prev.log_x);
                set_dimensions(prev.log_x, prev.log_y);
            }
            // SAFETY: Neither `ACTIVE` nor the thread-local fixture references `self.base` or
            // `self.extended`, all `with_world` borrows of `self` have ended, and both slices
            // came from `Box::into_raw` in `with_assertions`. `self.shared.map` addresses only
            // thread-lifetime `STATICS`, so copied `Services` tables retain no freed pointers.
            unsafe {
                drop(Box::from_raw(self.base));
                drop(Box::from_raw(self.extended));
            }
        }
    }
}

#[cfg(test)]
mod assertion_tests {
    use super::{Map, tile_index_diff_c_by_diag_dir, tile_index_diff_c_by_dir};
    use crate::direction_type::{Axis, DiagDirection, Direction};
    use std::cell::Cell;

    thread_local! {
        static TILE_ADD_ASSERTS: Cell<u32> = const { Cell::new(0) };
    }
    extern "C" fn record_tile_add_assertion(
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
        _: u32,
    ) {
        TILE_ADD_ASSERTS.set(TILE_ADD_ASSERTS.get() + 1);
    }

    fn native_map(size: &u32, log_y: &u32) -> Map {
        const LOG_X: u32 = 6;
        let statics = super::MapStatics {
            base: std::ptr::null(),
            extended: std::ptr::null(),
            size: std::ptr::from_ref(size),
            log_x: &LOG_X,
            log_y: std::ptr::from_ref(log_y),
            assertions: true,
        };
        // SAFETY: The width is live for capture; the caller retains log_y while
        // using the context. dimensions neither loads nor accesses tile arrays.
        unsafe { statics.dimensions() }
    }

    /// Cases derived from pinned map.cpp:90-104 on a 64x64 map. Returning
    /// assertion handlers preserve the original result and failure count;
    /// release builds perform only the original direct addition.
    #[test]
    fn native_debug_tile_add_reconstructs_and_asserts() {
        use crate::tile_type::TileIndex;
        if crate::services_assert::isolate_test_record(
            "map_func::assertion_tests::native_debug_tile_add_reconstructs_and_asserts",
        ) {
            return;
        }
        let size = 4096;
        let cases = [
            (650, 65, 715, 0),         // (10,10) + (1,1): inside the map.
            (640, -1, 639, 1),         // (0,10) + (-1,0): only the x assertion fails.
            (10, -64, 0xffff_ffca, 2), // (10,0) + (0,-1): y, then wrap assertion.
            (0, -65, 0xffff_ffbf, 3),  // (0,0) + (-1,-1): all three assertions.
        ];
        for debug in [false, true] {
            let map = native_map(&size, &6);
            for (tile, offset, expected, failures) in cases {
                crate::services_assert::clear_failures();
                let result = super::with_native_debug(debug, || {
                    map.tile_add(TileIndex::from_base(tile), offset)
                });
                assert_eq!(result, TileIndex::from_base(expected));
                assert_eq!(
                    crate::services_assert::failure_count(),
                    if debug { failures } else { 0 },
                    "debug={debug} tile={tile} offset={offset}",
                );
            }
        }
    }

    /// An empty allocation has no tiles, but keeps the original map geometry.
    /// On 64x128, (10,63) + (0,1) is (10,64), tile 4106.
    #[test]
    fn zero_backend_native_debug_uses_map_geometry() {
        use crate::tile_type::TileIndex;
        if crate::services_assert::isolate_test_record(
            "map_func::assertion_tests::zero_backend_native_debug_uses_map_geometry",
        ) {
            return;
        }
        for debug in [false, true] {
            let map = native_map(&0, &7);
            let result =
                super::with_native_debug(debug, || map.tile_add(TileIndex::from_base(4042), 64));
            assert_eq!(result, TileIndex::from_base(4106));
            assert_eq!(crate::services_assert::failure_count(), 0);
        }
    }

    /// All three composed helpers reach `TileAdd`'s native-debug assertions;
    /// release-with-asserts still performs only the original direct addition.
    #[test]
    fn tile_add_wrappers_use_native_policy_and_preserve_results() {
        use crate::tile_type::TileIndex;
        if crate::services_assert::isolate_test_check(
            "map_func::assertion_tests::tile_add_wrappers_use_native_policy_and_preserve_results",
            record_tile_add_assertion,
        ) {
            return;
        }
        let size = 4096;
        for debug in [false, true] {
            let map = native_map(&size, &6);
            TILE_ADD_ASSERTS.set(0);
            let results = super::with_native_debug(debug, || {
                [
                    map.tile_add_xy(TileIndex::from_base(0), -1, 0),
                    map.tile_add_by_dir(TileIndex::from_base(0), Direction::DIR_NE),
                    map.tile_add_by_diag_dir(TileIndex::from_base(0), DiagDirection::DIAGDIR_NE),
                ]
            });
            assert_eq!(results, [TileIndex::from_base(u32::MAX); 3]);
            assert_eq!(TILE_ADD_ASSERTS.get(), if debug { 6 } else { 0 });
        }
    }

    /// The native assertion stops each direction helper before its invalid table index is
    /// used: the isolated child's policy ends the process at the failed assertion.
    #[test]
    fn axis_offset_stops_at_its_assertion() {
        if crate::services_assert::isolate_test_exit(
            "map_func::assertion_tests::axis_offset_stops_at_its_assertion",
        ) {
            return;
        }
        let _ = Map::from_log_x(6).offs_by_axis(Axis::AXIS_END);
    }
    #[test]
    fn diag_direction_offset_stops_at_its_assertion() {
        if crate::services_assert::isolate_test_exit(
            "map_func::assertion_tests::diag_direction_offset_stops_at_its_assertion",
        ) {
            return;
        }
        let _ = tile_index_diff_c_by_diag_dir(DiagDirection::DIAGDIR_END);
    }
    #[test]
    fn direction_offset_stops_at_its_assertion() {
        if crate::services_assert::isolate_test_exit(
            "map_func::assertion_tests::direction_offset_stops_at_its_assertion",
        ) {
            return;
        }
        let _ = tile_index_diff_c_by_dir(Direction::DIR_END);
    }
}

/// The offset tables and coordinate splits on a 256-wide map, against literal tile indices.
#[cfg(test)]
mod offset_tests {
    use super::Map;
    use crate::direction_type::{DiagDirection, Direction};
    use crate::tile_type::TileIndex;

    #[test]
    fn map_offsets_follow_the_original_tables() {
        let map = Map::from_log_x(8);
        let diag = |dir| {
            map.tile_add_by_diag_dir(TileIndex::from_base(0x1010), dir)
                .base()
        };
        assert_eq!(diag(DiagDirection::DIAGDIR_NE), 0x100f);
        assert_eq!(diag(DiagDirection::DIAGDIR_SE), 0x1110);
        let dir = |tile, dir| map.tile_add_by_dir(TileIndex::from_base(tile), dir).base();
        assert_eq!(dir(0x1010, Direction::DIR_N), 0x0f0f);
        assert_eq!(dir(0x1010, Direction::DIR_SW), 0x1011);
        assert_eq!(dir(0, Direction::DIR_N), 0_u32.wrapping_sub(257));
        assert_eq!(
            (
                map.tile_x(TileIndex::from_base(0x1234)),
                map.tile_y(TileIndex::from_base(0x1234))
            ),
            (0x34, 0x12)
        );
    }
}

/// How a map reader reports a failed source assertion (#997): at the helper that required the
/// tile, with the requirer's predicate, once; and not at all where it has no reporting reader.
#[cfg(test)]
mod reporting_tests {
    use super::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::tile_type::{TileIndex, TileType};

    /// A four-tile map of clear tiles but water tile 1, over backing one tile longer than its
    /// count, and a shared table with `movement` as its movement table.
    fn world(movement: *const crate::movement::MovementServices) -> World<'static> {
        let base: Box<[BaseTileLayout]> = (0..5)
            .map(|tile| BaseTileLayout {
                kind: if tile == 1 {
                    TileType::MP_WATER
                } else {
                    TileType::MP_CLEAR
                }
                .to_underlying()
                    << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..5)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions: true,
            },
            1,
        );
        World::new(Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            movement,
            ..crate::test_tables::SHARED
        })))
    }

    /// Test 6: a failed `require_type` reports the calling helper's file and the requirer's
    /// predicate, once; a failed `require_range` reports its own predicate, not the type's.
    #[test]
    fn requirements_report_the_requiring_helper_and_their_own_predicate() {
        if crate::services_assert::isolate_test_record(
            "map_func::reporting_tests::requirements_report_the_requiring_helper_and_their_own_predicate",
        ) {
            return;
        }
        let w = world(&crate::test_tables::MOVEMENT);
        // Tile 0 is clear; tile 1 is water, so `IsSnowTile`'s `IsTileType(t, MP_CLEAR)` fails
        // in the clear-tile reader.
        assert_eq!(
            crate::clear_map::is_snow_tile(&w.types, TileIndex::from_base(0)),
            Some(false)
        );
        assert_eq!(crate::services_assert::failure_count(), 0);
        let _ = crate::clear_map::is_snow_tile(&w.types, TileIndex::from_base(1));
        let failures = crate::services_assert::failures();
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].file.ends_with("clear_map.rs"), "{failures:?}");
        assert_eq!(
            failures[0].expression,
            "crate::tile_map::get_tile_type_from_fields(&fields) == kind"
        );
        crate::services_assert::clear_failures();
        // Tile 4 lies past the map: `GetTileType`'s bounds assertion fails in its own reader.
        let _ = crate::tile_map::get_tile_type(&w.types, TileIndex::from_base(4));
        let failures = crate::services_assert::failures();
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].file.ends_with("tile_map.rs"), "{failures:?}");
        assert_eq!(failures[0].expression, "tile < self.count()");
    }

    /// Test 7: a reader whose table has no movement table keeps the `live map scalar` panic
    /// while a returning entry is bound, through `World::kind` and `World::asserted`, and
    /// reports nothing; a reader with one, or its stripped copy that retries, reports once at
    /// each failed check and reads on.
    #[test]
    fn only_a_reader_with_a_movement_table_reports() {
        if crate::services_assert::isolate_test_record(
            "map_func::reporting_tests::only_a_reader_with_a_movement_table_reports",
        ) {
            return;
        }
        let bare = world(std::ptr::null());
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            bare.kind(TileIndex::from_base(4))
        }));
        let panic = read.expect_err("a reader with no movement table has no retry");
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied());
        assert_eq!(message, Some("live map scalar"));
        assert_eq!(crate::services_assert::failure_count(), 0);
        // `World::asserted` keeps the same retry condition as `World::kind`.
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            bare.asserted(move |m| crate::tile_map::get_tile_type(m, TileIndex::from_base(4)))
        }));
        assert!(
            read.is_err(),
            "a reader with no movement table has no retry"
        );
        assert_eq!(crate::services_assert::failure_count(), 0);
        let reporting = world(&crate::test_tables::MOVEMENT);
        assert_eq!(reporting.kind(TileIndex::from_base(4)), TileType::MP_CLEAR);
        let stripped = World {
            types: reporting.types.without_native_assert(),
            shared: reporting.shared,
            dimensions: reporting.dimensions,
        };
        assert_eq!(
            stripped.asserted(move |m| crate::tile_map::get_tile_type(m, TileIndex::from_base(4))),
            TileType::MP_CLEAR
        );
        let failures = crate::services_assert::failures();
        assert_eq!(failures.len(), 2, "{failures:?}");
        assert_eq!(failures[0].expression, "tile < self.count()");
    }
}
