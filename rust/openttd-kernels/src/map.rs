/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `map.cpp`: the map's storage, its allocation and the bodies that walk it.
//!
//! The map is one process-wide record, [`MapStorage`]: the two tile arrays, the dimensions and
//! the land count. C++ reads and writes it in place as `_rust_map`, through the accessors of
//! `Tile` and `Map`; Rust reaches it through `Services::map`, which names the same record in
//! the game and a fixture's record in a test.
//!
//! **Contract.** The game-state mutex serializes every access but one, and only [`allocate`]
//! writes the dimensions or replaces the arrays. Nothing holds a tile's address across it: a
//! C++ `Tile` holds an index, and a [`World`] is opened after an allocation and dropped before
//! the next, which generation, a load and `InitializeGame` run outside of. What outlives an
//! allocation is the address of the record, which is a static and never moves. No reference to
//! the record or to a tile is formed; each access is a field-sized load or store.
//!
//! The one access outside the mutex is the link graph worker's read of the two dimensions
//! ([`worker_dimensions`]). `InitializeGame` allocates the new map before
//! `LinkGraphSchedule::Clear` aborts and joins the jobs, so a worker may observe the old
//! dimensions, the new or one of each, and the result of the aborted job is discarded. Those
//! loads and the stores of [`allocate`] are therefore atomic. Every other load is plain: it runs
//! on the thread that allocates, or is ordered with it by the mutex.
#![deny(unsafe_code)]

use crate::bitmath_func::find_first_bit;
use crate::debug::debug;
use crate::direction_type::DiagDirection;
use crate::game_state::GameState;
use crate::map_func::{Map, World};
use crate::map_type::{MAX_MAP_SIZE, MIN_MAP_SIZE};
use crate::math::is_inside_mm;
use crate::services::Services;
use crate::settings_type::settings_game;
use crate::tile_type::{TileIndex, TileType};
use std::alloc::{Layout, alloc_zeroed, dealloc, handle_alloc_error};
use std::sync::atomic::{AtomicU32, Ordering};

crate::abi::shared_records! {
    fn abi_record;
    /// Data stored per tile, together with [`ExtendedTileLayout`].
    /// See the original `docs/landscape.html` for the exact meaning of the members.
    #[derive(Debug)]
    "TileBaseStorage" ["map"] => pub struct BaseTileLayout {
        /// The type (bits 4..7), bridges (2..3), rainforest/desert (0..1).
        pub r#type: u8,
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
    /// Data stored per tile, together with [`BaseTileLayout`].
    /// See the original `docs/landscape.html` for the exact meaning of the members.
    #[derive(Debug)]
    "TileExtendedStorage" ["map"] => pub struct ExtendedTileLayout {
        /// General purpose.
        pub m6: u8,
        /// Primarily used for `NewGRF` support.
        pub m7: u8,
        /// General purpose.
        pub m8: u16,
    }
    /// The statics of `Tile` and `Map`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDMapStorage" ["map"] => pub struct MapStorage {
        /// `Tile::base_tiles`: the base tiles of the map; null before the first allocation.
        pub base: *mut BaseTileLayout,
        /// `Tile::extended_tiles`: the extended tiles of the map.
        pub extended: *mut ExtendedTileLayout,
        /// `Map::log_x`: `2^log_x == size_x`.
        pub log_x: u32,
        /// `Map::log_y`: `2^log_y == size_y`.
        pub log_y: u32,
        /// `Map::size_x`: size of the map along the X.
        pub size_x: u32,
        /// `Map::size_y`: size of the map along the Y.
        pub size_y: u32,
        /// `Map::size`: the number of tiles on the map.
        pub size: u32,
        /// `Map::tile_mask`: `size - 1` (to mask the map size).
        pub tile_mask: u32,
        /// `Map::initial_land_count`: initial number of land tiles on the map.
        pub initial_land_count: u32,
        /// Whether the build asserts. A constant of the build, held beside the map because the
        /// native tests and the Rust fixtures run one build under both policies.
        pub assertions: bool,
    }
}

impl MapStorage {
    /// The statics before the first `Map::Allocate`.
    pub(crate) const EMPTY: Self = Self {
        base: std::ptr::null_mut(),
        extended: std::ptr::null_mut(),
        log_x: 0,
        log_y: 0,
        size_x: 0,
        size_y: 0,
        size: 0,
        tile_mask: 0,
        initial_land_count: 0,
        assertions: cfg!(feature = "native-assert"),
    };
}

/* Map::Allocate bounds both dimensions by MAX_MAP_SIZE. Even the largest allocation is
 * 128 MiB, below isize::MAX on a 32-bit target. */
const _: () = assert!(
    MAX_MAP_SIZE as u64 * MAX_MAP_SIZE as u64 * size_of::<BaseTileLayout>() as u64
        <= i32::MAX as u64
);

/// The map, which C++ declares in `map_func.h`.
#[expect(unsafe_code, reason = "exports the storage under its C name")]
#[unsafe(export_name = "_rust_map")]
static MAP: GameState<MapStorage> = GameState::new(MapStorage::EMPTY);

/// The map that `allocate` replaces, for a test's shared table.
#[cfg(test)]
pub(crate) fn storage() -> *mut MapStorage {
    MAP.get()
}

/// `std::make_unique<T[]>(size)`: `size` zeroed tiles.
#[expect(unsafe_code, reason = "allocates a tile array")]
fn new_tiles<T>(size: u32) -> *mut T {
    let layout = tiles_layout::<T>(size);
    // SAFETY: `allocate` checked the map's dimensions, so the layout is not empty.
    let tiles = unsafe { alloc_zeroed(layout) };
    if tiles.is_null() {
        handle_alloc_error(layout);
    }
    tiles.cast()
}

/// Free the `size` tiles of [`new_tiles`]; null, before the first allocation, frees nothing.
#[expect(unsafe_code, reason = "frees a tile array")]
fn delete_tiles<T>(tiles: *mut T, size: u32) {
    if !tiles.is_null() {
        // SAFETY: `new_tiles` allocated `tiles` for `size` tiles, and by the module's contract
        // nothing holds the address of one.
        unsafe { dealloc(tiles.cast(), tiles_layout::<T>(size)) };
    }
}

/// The layout of an array of `size` tiles.
fn tiles_layout<T>(size: u32) -> Layout {
    Layout::array::<T>(size as usize).expect("MAX_MAP_SIZE bounds the arrays")
}

/// `Map::Allocate`: (re)allocates a map with the given dimension, where `size_x` is the width
/// of the map along the NE/SW edge and `size_y` the 'height' of the map along the SE/NW edge.
#[expect(
    unsafe_code,
    reason = "field-sized accesses of the map's static, atomic for the dimensions the worker reads"
)]
pub(crate) fn allocate(services: &Services, size_x: u32, size_y: u32) {
    /* Make sure that the map size is within the limits and that
     * size of both axes is a power of 2. */
    if !is_inside_mm(
        size_x as usize,
        MIN_MAP_SIZE as usize,
        MAX_MAP_SIZE as usize + 1,
    ) || !is_inside_mm(
        size_y as usize,
        MIN_MAP_SIZE as usize,
        MAX_MAP_SIZE as usize + 1,
    ) || (size_x & (size_x - 1)) != 0
        || (size_y & (size_y - 1)) != 0
    {
        crate::error_func::fatal_error(services, "Invalid map size");
    }

    debug!(map, 1, "Allocating map of size {}x{}", size_x, size_y);

    let map = MAP.get();
    // SAFETY: The module's contract: this is the one writer, under the game-state mutex, and
    // the arrays belong to the dimensions they were allocated for.
    unsafe {
        // The old arrays are freed with the size they were allocated for.
        let old_size = (*map).size;

        (*map).log_x = u32::from(find_first_bit(u64::from(size_x)));
        (*map).log_y = u32::from(find_first_bit(u64::from(size_y)));
        AtomicU32::from_ptr(&raw mut (*map).size_x).store(size_x, Ordering::Relaxed);
        AtomicU32::from_ptr(&raw mut (*map).size_y).store(size_y, Ordering::Relaxed);
        (*map).size = size_x * size_y;
        (*map).tile_mask = (*map).size - 1;

        let base = new_tiles((*map).size);
        delete_tiles(std::ptr::replace(&raw mut (*map).base, base), old_size);
        let extended = new_tiles((*map).size);
        delete_tiles(
            std::ptr::replace(&raw mut (*map).extended, extended),
            old_size,
        );
    }

    crate::water_regions::allocate_water_regions(services);
}

/// `Map::Allocate`, for `InitializeGame` and the native tests.
#[expect(unsafe_code, reason = "an export for the C++ facade")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_map_allocate(services: &Services, size_x: u32, size_y: u32) {
    allocate(services, size_x, size_y);
}

/// `Map::MaxX()` and `Map::MaxY()` as the link graph worker reads them (the module's contract).
#[expect(
    unsafe_code,
    reason = "atomic loads of two fields of the map's static, off the game thread"
)]
pub(crate) fn worker_dimensions(services: &Services) -> (u32, u32) {
    let map = services.map;
    // SAFETY: `services.map` names a record that lives for the process, and the only stores
    // that can run beside these loads are the atomic ones of `allocate`.
    let (size_x, size_y) = unsafe {
        (
            AtomicU32::from_ptr(&raw mut (*map).size_x).load(Ordering::Relaxed),
            AtomicU32::from_ptr(&raw mut (*map).size_y).load(Ordering::Relaxed),
        )
    };
    (size_x.wrapping_sub(1), size_y.wrapping_sub(1))
}

impl World<'_> {
    /// `Map::CountLandTiles`.
    #[expect(unsafe_code, reason = "a field-sized store to the map's static")]
    pub(crate) fn count_land_tiles(&self) {
        /* Count number of tiles that are land. */
        let mut initial_land_count = 0;
        for tile in Map::iterate(self.types.count()) {
            initial_land_count += u32::from(!self.is_water_tile(tile));
        }

        /* Compensate for default values being set for (or users are most familiar with) at least
         * very low sea level. Dividing by 12 adds roughly 8%. */
        initial_land_count += initial_land_count / 12;
        initial_land_count = initial_land_count.min(self.types.count());
        // SAFETY: The module's contract.
        unsafe { (*self.shared.map).initial_land_count = initial_land_count };
    }

    /// `DistanceFromEdgeDir`: gets the distance to the edge of the map in given direction.
    /// Returns the distance from the edge in tiles.
    pub(crate) fn distance_from_edge_dir(&self, tile: TileIndex, dir: DiagDirection) -> u32 {
        let map = self.dimensions;
        let freeform = || u32::from(settings_game().construction.freeform_edges.get());
        match dir {
            DiagDirection::DIAGDIR_NE => map.tile_x(tile).wrapping_sub(freeform()),
            DiagDirection::DIAGDIR_NW => map.tile_y(tile).wrapping_sub(freeform()),
            DiagDirection::DIAGDIR_SW => map.max_x().wrapping_sub(map.tile_x(tile)).wrapping_sub(1),
            DiagDirection::DIAGDIR_SE => Map::max_y(self.size_y())
                .wrapping_sub(map.tile_y(tile))
                .wrapping_sub(1),
            _ => crate::services_assert::not_reached(),
        }
    }

    /// `GetClosestWaterDistance`: finds the distance for the closest tile with water/land given
    /// a tile. `water` is whether to find water or land. Returns the distance to nearest water
    /// (max 0x7F) / land (max 0x1FF; 0x200 if there is no land).
    #[expect(
        clippy::cast_sign_loss,
        reason = "GetClosestWaterDistance's int x and y converted to IsInsideMM's size_t"
    )]
    pub(crate) fn get_closest_water_distance(&self, tile: TileIndex, water: bool) -> u32 {
        const DDX: [i32; DiagDirection::DIAGDIR_END.to_underlying() as usize] = [-1, 1, 1, -1];
        const DDY: [i32; DiagDirection::DIAGDIR_END.to_underlying() as usize] = [1, 1, -1, -1];

        if self.has_tile_water_ground(tile) == water {
            return 0;
        }

        let max_dist: u32 = if water { 0x7F } else { 0x200 };

        let map = self.dimensions;
        let mut x = map.tile_x(tile).cast_signed();
        let mut y = map.tile_y(tile).cast_signed();

        let max_x = map.max_x() as usize;
        let max_y = Map::max_y(self.size_y()) as usize;
        let min_xy = usize::from(settings_game().construction.freeform_edges.get());

        /* go in a 'spiral' with increasing manhattan distance in each iteration */
        for dist in 1..max_dist {
            /* next 'diameter' */
            y -= 1;

            /* going counter-clockwise around this square */
            for (dx, dy) in DDX.into_iter().zip(DDY) {
                /* each side of this square has length 'dist' */
                for _ in 0..dist {
                    /* MP_VOID tiles are not checked (interval is [min; max) for IsInsideMM()) */
                    if is_inside_mm(x as usize, min_xy, max_x)
                        && is_inside_mm(y as usize, min_xy, max_y)
                    {
                        let t = map.tile_xy(x.cast_unsigned(), y.cast_unsigned());
                        if self.has_tile_water_ground(t) == water {
                            return dist;
                        }
                    }
                    x += dx;
                    y += dy;
                }
            }
        }

        if !water {
            /* no land found - is this a water-only map? */
            for t in Map::iterate(self.types.count()) {
                if !self.is_tile_type(t, TileType::MP_VOID)
                    && !self.is_tile_type(t, TileType::MP_WATER)
                {
                    return 0x1FF;
                }
            }
        }

        max_dist
    }
}

#[cfg(test)]
mod tests {
    use crate::map_func::Map;
    use crate::map_func::fixture::TestMap;
    use crate::settings_type::settings_game;
    use crate::tile_type::TileType;

    /// The distance from (`x`, `y`) on a map of `kind` tiles but for those of `other` at
    /// `others`.
    fn distance(
        (log_x, log_y): (u32, u32),
        kind: TileType,
        (other, others): (TileType, &[(u32, u32)]),
        (x, y): (u32, u32),
        water: bool,
    ) -> u32 {
        let map = Map::from_log_x(log_x);
        settings_game().construction.freeform_edges.set(true);
        let mut tiles = TestMap::new(log_x, log_y);
        tiles.fill_tile_type(kind);
        for &(x, y) in others {
            tiles.set_tile_type(map.tile_xy(x, y), other);
        }
        tiles.with_world(|w| w.get_closest_water_distance(map.tile_xy(x, y), water))
    }

    /// `GetClosestWaterDistance` from the middle of a 64 by 64 map: the tile itself, the
    /// nearest hit in each direction by Manhattan distance, and no water within reach.
    #[test]
    fn closest_water_is_the_nearest_by_manhattan_distance() {
        let near = |others: &[(u32, u32)]| {
            distance(
                (6, 6),
                TileType::MP_CLEAR,
                (TileType::MP_WATER, others),
                (30, 30),
                true,
            )
        };
        assert_eq!(near(&[(30, 30)]), 0);
        assert_eq!(near(&[(30, 27)]), 3);
        assert_eq!(near(&[(25, 30)]), 5);
        assert_eq!(near(&[(30, 34)]), 4);
        assert_eq!(near(&[(36, 30)]), 6);
        assert_eq!(near(&[(33, 28), (30, 38)]), 5);
        // The southern edge's tiles are not checked.
        assert_eq!(near(&[(63, 30), (30, 63)]), 0x7F);
        assert_eq!(near(&[]), 0x7F);
    }

    /// The search for land: a map of water and void alone has none, and land beyond the reach
    /// of the spiral is told apart from it.
    #[test]
    fn closest_land_tells_no_land_from_land_out_of_reach() {
        let land = |size, others: &[(u32, u32)]| {
            distance(
                size,
                TileType::MP_WATER,
                (TileType::MP_CLEAR, others),
                (1, 1),
                false,
            )
        };
        assert_eq!(land((6, 6), &[(2, 1)]), 1);
        assert_eq!(land((6, 6), &[]), 0x200);
        assert_eq!(land((10, 6), &[(1000, 1)]), 0x1FF);
        assert_eq!(
            distance(
                (6, 6),
                TileType::MP_WATER,
                (TileType::MP_VOID, &[(63, 63)]),
                (1, 1),
                false
            ),
            0x200
        );
    }
}
