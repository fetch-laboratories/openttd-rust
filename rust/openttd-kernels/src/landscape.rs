/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Slope heights, the map's water borders and the tile-loop frequency of `landscape.cpp`
//! and `landscape.h`.

pub(crate) mod foundation;

use crate::geometry_type::Point;
use crate::map_func::{Map, World};
use crate::math::{ceil_div, clamp};
use crate::movement;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::slope_func::{
    get_halftile_foundation_corner, get_halftile_slope_corner, get_highest_slope_corner,
    get_rail_foundation_corner, get_slope_max_pixel_z, halftile_slope, is_foundation,
    is_halftile_slope, is_leveled_foundation, is_non_continuous_foundation,
    is_special_rail_foundation, is_steep_slope, opposite_corner, remove_halftile_slope,
    slope_with_one_corner_raised, slope_with_three_corners_raised, steep_slope,
};
use crate::slope_type::{Corner, Foundation, Slope};
use crate::tile_type::{TILE_HEIGHT, TILE_PIXELS, TILE_SIZE, TileIndex};
use crate::zoom_type::{ZOOM_BASE, ZOOM_BASE_SHIFT};

/// `TILE_SIZE`, as the `int` the coordinates are.
const SIZE: i32 = TILE_SIZE.cast_signed();

/// `RemapCoords`: map 3D world or tile coordinate to equivalent 2D coordinate as used in the
/// viewports and smallmap. `x`, `y` and `z` are world or tile coordinates, which run in SW, SE
/// and N direction in the 2D view.
pub(crate) const fn remap_coords(x: i32, y: i32, z: i32) -> Point {
    Point {
        x: y.wrapping_sub(x).wrapping_mul(2 * ZOOM_BASE),
        y: y.wrapping_add(x).wrapping_sub(z).wrapping_mul(ZOOM_BASE),
    }
}

/// `RemapCoords2(TileX(tile) * TILE_SIZE, TileY(tile) * TILE_SIZE)`: the 2D coordinate of a tile's
/// northern corner.
pub(crate) fn remap_tile_coords(s: &Shared, tile: TileIndex) -> Point {
    let world = World::new(s);
    let map = world.dimensions;
    remap_coords2(
        &world,
        map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed(),
        map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed(),
    )
}

/// `InverseRemapCoords`: map 2D viewport or smallmap coordinate to 3D world or tile coordinate.
/// Function assumes `z == 0`. For other values of `z`, add `z` to `y` before the call. Smaller
/// values may get rounded.
pub(crate) const fn inverse_remap_coords(x: i32, y: i32) -> Point {
    let y = y.wrapping_mul(2);
    Point {
        x: y.wrapping_sub(x) >> (2 + ZOOM_BASE_SHIFT),
        y: y.wrapping_add(x) >> (2 + ZOOM_BASE_SHIFT),
    }
}

/// `RemapCoords2`: map 3D world or tile coordinate to equivalent 2D coordinate as used in the
/// viewports and smallmap. Same as [`remap_coords`], except the Z coordinate is read from the
/// map.
pub(crate) fn remap_coords2(world: &World<'_>, x: i32, y: i32) -> Point {
    let z = movement::table(world.shared).get_slope_pixel_z_in(world, x, y, false);
    remap_coords(x, y, z)
}

/// `InverseRemapCoords2`: map 2D viewport or smallmap coordinate to 3D world or tile coordinate.
/// Function takes into account height of tiles and foundations.
///
/// `x` and `y` are the viewport 2D coordinate. With `clamp_to_map` the coordinate outside of the
/// map is clamped to the closest, non-void tile within the map. Returns the 3D world coordinate
/// of the point visible at the given screen coordinate (3D perspective), and whether coordinates
/// were clamped.
///
/// Inverse of [`remap_coords2`]. Smaller values may get rounded.
#[expect(
    clippy::cast_possible_wrap,
    reason = "the original converts the unsigned bounds to the `int`s of `Clamp`"
)]
#[inline(never)] // Callgrind names it.
pub(crate) fn inverse_remap_coords2(
    world: &World<'_>,
    x: i32,
    y: i32,
    clamp_to_map: bool,
) -> (Point, bool) {
    // Not clamping yet.
    let mut clamped = false;

    // Initial x/y world coordinate is like if the landscape was completely flat on height 0.
    let mut pt = inverse_remap_coords(x, y);

    let construction = &settings_game().construction;
    let min_coord = if construction.freeform_edges.get() {
        SIZE
    } else {
        0
    };
    let max_x = (world.dimensions.max_x() * TILE_SIZE - 1) as i32;
    let max_y = (Map::max_y(world.size_y()) * TILE_SIZE - 1) as i32;

    if clamp_to_map {
        // Bring the coordinates near to a valid range. At the top we allow a number of extra
        // tiles. This is mostly due to the tiles on the north side of the map possibly being drawn
        // higher due to the extra height levels.
        let map_height_limit = u32::from(construction.map_height_limit.get());
        let extra_tiles = ceil_div(map_height_limit * TILE_HEIGHT, TILE_PIXELS.cast_unsigned());
        let least = -(extra_tiles as i32) * SIZE;
        let old_pt = pt;
        pt.x = clamp(pt.x, least, max_x);
        pt.y = clamp(pt.y, least, max_y);
        clamped = pt != old_pt;
    }

    // Now find the Z-world coordinate by fix point iteration.
    // This is a bit tricky because the tile height is non-continuous at foundations.
    // The clicked point should be approached from the back, otherwise there are regions that are
    // not clickable. (FOUNDATION_HALFTILE_LOWER on SLOPE_STEEP_S hides north halftile completely)
    // So give it a z-malus of 4 in the first iterations.
    let table = movement::table(world.shared);
    let height_at = |offset: i32| {
        let (x, y) = (pt.x.wrapping_add(offset), pt.y.wrapping_add(offset));
        if clamp_to_map {
            let (x, y) = (clamp(x, min_coord, max_x), clamp(y, min_coord, max_y));
            table.get_slope_pixel_z_in(world, x, y, false)
        } else {
            table.get_slope_pixel_z_outside_map_in(world, x, y)
        }
    };
    let mut z = 0_i32;
    for _ in 0..5 {
        z = height_at(z.max(4) - 4) / 2;
    }
    for m in (1..=3).rev() {
        z = height_at(z.max(m) - m) / 2;
    }
    for _ in 0..5 {
        z = height_at(z) / 2;
    }

    pt.x = pt.x.wrapping_add(z);
    pt.y = pt.y.wrapping_add(z);
    if clamp_to_map {
        let old_pt = pt;
        pt.x = clamp(pt.x, min_coord, max_x);
        pt.y = clamp(pt.y, min_coord, max_y);
        clamped = clamped || pt != old_pt;
    }

    (pt, clamped)
}

/// `InverseRemapCoords2`, without clamping.
///
/// # Safety
/// `pt` is writable.
#[expect(unsafe_code, reason = "a C ABI export that stores its result")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_inverse_remap_coords2(x: i32, y: i32, pt: *mut Point) {
    let world = World::new(crate::services_assert::shared());
    let (point, _) = inverse_remap_coords2(&world, x, y, false);
    // SAFETY: This function's contract.
    unsafe { pt.write(point) };
}

/// `_slope_to_sprite_offset`: landscape slope => sprite. C++ reads it by its symbol.
#[expect(unsafe_code, reason = "exports the table under its C++ name")]
#[unsafe(export_name = "_slope_to_sprite_offset")]
pub(crate) static SLOPE_TO_SPRITE_OFFSET: [u8; 32] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0, //
    0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 17, 0, 15, 18, 0,
];

/// `GetSlopeZInCorner`: determine the Z height of a corner relative to `TileZ`.
///
/// The slope must not be a halftile slope.
pub(crate) fn get_slope_z_in_corner(tileh: Slope, corner: Corner) -> i32 {
    native_assert!(!is_halftile_slope(tileh));
    i32::from((tileh & slope_with_one_corner_raised(corner)) != Slope::SLOPE_FLAT)
        + i32::from(tileh == steep_slope(corner))
}

/// `GetSlopePixelZInCorner`: determine the Z height of a corner relative to `TileZ`, in pixels.
///
/// The slope must not be a halftile slope.
pub(crate) fn get_slope_pixel_z_in_corner(tileh: Slope, corner: Corner) -> i32 {
    get_slope_z_in_corner(tileh, corner) * TILE_HEIGHT.cast_signed()
}

/// `GetFoundationPixelSlope`: get slope of a tile on top of a (possible) foundation, and the z of
/// the foundation, in pixels.
/// If a tile does not have a foundation, the function returns the same as `GetTilePixelSlope`.
pub(crate) fn get_foundation_pixel_slope(world: &World<'_>, tile: TileIndex) -> (Slope, i32) {
    let (s, z) = movement::table(world.shared).get_foundation_slope_in(world, tile);
    (s, z.wrapping_mul(TILE_HEIGHT.cast_signed()))
}

/// `GetPartialPixelZ`'s body, which returns `None` where either of the original's
/// `default: NOT_REACHED()` arms is taken. Unsigned and signed C++ operations keep their
/// types: `TILE_SIZE` and `TILE_HEIGHT` are unsigned, so an expression that names one wraps
/// unsigned and shifts logically, and the others shift the signed value before the
/// conversion to the `uint` result. Signed additions wrap, adding no panic path.
// Casts implement the original's unsigned promotions and its conversion to `uint`.
#[allow(clippy::too_many_lines)] // The original's switch over 20 slopes, kept together.
#[allow(
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "GetPartialPixelZ's (int)TILE_SIZE, its int operands promoted to uint and its int results returned as uint"
)]
#[inline]
fn partial_pixel_z(x: i32, y: i32, corners: Slope) -> Option<u32> {
    if is_halftile_slope(corners) {
        /* A foundation is placed on half the tile at a specific corner. This means that,
         * depending on the corner, that one half of the tile is at the maximum height. */
        match get_halftile_slope_corner(corners) {
            Corner::CORNER_W => {
                if x > y {
                    return Some(get_slope_max_pixel_z(corners) as u32);
                }
            }
            Corner::CORNER_S => {
                if x.wrapping_add(y) >= TILE_SIZE as i32 {
                    return Some(get_slope_max_pixel_z(corners) as u32);
                }
            }
            Corner::CORNER_E => {
                if x <= y {
                    return Some(get_slope_max_pixel_z(corners) as u32);
                }
            }
            Corner::CORNER_N => {
                if x.wrapping_add(y) < TILE_SIZE as i32 {
                    return Some(get_slope_max_pixel_z(corners) as u32);
                }
            }
            _ => return None,
        }
    }

    let (ux, uy) = (x as u32, y as u32);
    Some(match remove_halftile_slope(corners) {
        Slope::SLOPE_FLAT => 0,

        /* One corner is up.*/
        Slope::SLOPE_N => {
            if x.wrapping_add(y) <= TILE_SIZE as i32 {
                TILE_SIZE.wrapping_sub(ux).wrapping_sub(uy) >> 1
            } else {
                0
            }
        }
        Slope::SLOPE_E => {
            if y >= x {
                (1_i32.wrapping_add(y).wrapping_sub(x) >> 1) as u32
            } else {
                0
            }
        }
        Slope::SLOPE_S => {
            if x.wrapping_add(y) >= TILE_SIZE as i32 {
                (1_i32.wrapping_add(x).wrapping_add(y) as u32).wrapping_sub(TILE_SIZE) >> 1
            } else {
                0
            }
        }
        Slope::SLOPE_W => {
            if x >= y {
                (x.wrapping_sub(y) >> 1) as u32
            } else {
                0
            }
        }

        /* Two corners next to each other are up. */
        Slope::SLOPE_NE => TILE_SIZE.wrapping_sub(ux) >> 1,
        Slope::SLOPE_SE => (y.wrapping_add(1) >> 1) as u32,
        Slope::SLOPE_SW => (x.wrapping_add(1) >> 1) as u32,
        Slope::SLOPE_NW => TILE_SIZE.wrapping_sub(uy) >> 1,

        /* Three corners are up on the same level. */
        Slope::SLOPE_ENW => {
            if x.wrapping_add(y) >= TILE_SIZE as i32 {
                TILE_HEIGHT.wrapping_sub(
                    (1_i32.wrapping_add(x).wrapping_add(y) as u32).wrapping_sub(TILE_SIZE) >> 1,
                )
            } else {
                TILE_HEIGHT
            }
        }
        Slope::SLOPE_SEN => {
            if y < x {
                TILE_HEIGHT.wrapping_sub((x.wrapping_sub(y) >> 1) as u32)
            } else {
                TILE_HEIGHT
            }
        }
        Slope::SLOPE_WSE => {
            if x.wrapping_add(y) <= TILE_SIZE as i32 {
                TILE_HEIGHT.wrapping_sub(TILE_SIZE.wrapping_sub(ux).wrapping_sub(uy) >> 1)
            } else {
                TILE_HEIGHT
            }
        }
        Slope::SLOPE_NWS => {
            if x < y {
                TILE_HEIGHT.wrapping_sub((1_i32.wrapping_add(y).wrapping_sub(x) >> 1) as u32)
            } else {
                TILE_HEIGHT
            }
        }

        /* Two corners at opposite sides are up. */
        Slope::SLOPE_NS => {
            if x.wrapping_add(y) < TILE_SIZE as i32 {
                TILE_SIZE.wrapping_sub(ux).wrapping_sub(uy) >> 1
            } else {
                (1_i32.wrapping_add(x).wrapping_add(y) as u32).wrapping_sub(TILE_SIZE) >> 1
            }
        }
        Slope::SLOPE_EW => {
            if x >= y {
                (x.wrapping_sub(y) >> 1) as u32
            } else {
                (1_i32.wrapping_add(y).wrapping_sub(x) >> 1) as u32
            }
        }

        /* Very special cases. */
        Slope::SLOPE_ELEVATED => TILE_HEIGHT,

        /* Steep slopes. The top is at 2 * TILE_HEIGHT. */
        Slope::SLOPE_STEEP_N => {
            TILE_SIZE
                .wrapping_sub(ux)
                .wrapping_add(TILE_SIZE)
                .wrapping_sub(uy)
                >> 1
        }
        Slope::SLOPE_STEEP_E => TILE_SIZE.wrapping_add(1).wrapping_add(uy).wrapping_sub(ux) >> 1,
        Slope::SLOPE_STEEP_S => (1_i32.wrapping_add(x).wrapping_add(y) >> 1) as u32,
        Slope::SLOPE_STEEP_W => TILE_SIZE.wrapping_add(ux).wrapping_sub(uy) >> 1,

        _ => return None,
    })
}

/// `GetPartialPixelZ`: determines height at given coordinate of a slope.
///
/// At the northern corner (0, 0) the result is always a multiple of `TILE_HEIGHT`.
/// When the height is a fractional Z, then the height is rounded down. For example,
/// when at the height is 0 at x = 0 and the height is 8 at x = 16 (actually x = 0
/// of the next tile), then height is 0 at x = 1, 1 at x = 2, and 7 at x = 15.
/// `x` and `y` are coordinates from 0 to 15; `corners` is the slope to examine.
#[inline]
pub(crate) fn get_partial_pixel_z(x: i32, y: i32, corners: Slope) -> u32 {
    partial_pixel_z(x, y, corners).unwrap_or_else(|| crate::services_assert::not_reached())
}

/// Export of `GetPartialPixelZ` for the C++ facade, which takes the original's
/// `NOT_REACHED()` itself: `u64::MAX` stands for either default arm, and every other value
/// is the `uint` height, `u32::MAX` included.
#[allow(unsafe_code)] // Only the exported symbol attribute; the function is safe Rust.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_partial_pixel_z(x: i32, y: i32, corners: u8) -> u64 {
    partial_pixel_z(x, y, Slope::from_underlying(corners)).map_or(u64::MAX, u64::from)
}

/// `IsMapSurroundedByWater`'s scan over the map edge, `check_tile` and all, given the size
/// of the map and the slope and height of each corner it reads; the corners are read again
/// by the edge loops, as the original reads them.
fn scan_water_edges(
    size_x: u32,
    size_y: u32,
    mut slope: impl FnMut(u32, u32) -> (Slope, i32),
) -> bool {
    let mut check_tile = |x, y| {
        let (slope, h) = slope(x, y);
        (slope == Slope::SLOPE_FLAT) && (h == 0)
    };

    /* Check the map corners. */
    if !check_tile(0, 0) {
        return false;
    }
    if !check_tile(0, size_y) {
        return false;
    }
    if !check_tile(size_x, 0) {
        return false;
    }
    if !check_tile(size_x, size_y) {
        return false;
    }

    /* Check the map edges.*/
    for x in 0..=size_x {
        if !check_tile(x, 0) {
            return false;
        }
        if !check_tile(x, size_y) {
            return false;
        }
    }
    for y in 1..size_y {
        if !check_tile(0, y) {
            return false;
        }
        if !check_tile(size_x, y) {
            return false;
        }
    }

    true
}

/// `IsMapSurroundedByWater`: check if all tiles on the map edge should be considered
/// water borders: true if the edge of the map is flat and height 0, allowing for infinite
/// water borders.
pub(crate) fn is_map_surrounded_by_water(w: &crate::map_func::World<'_>) -> bool {
    scan_water_edges(w.dimensions.size_x(), w.size_y(), |x, y| {
        w.tile_pixel_slope_outside_map(x.cast_signed(), y.cast_signed())
    })
}

/// `ApplyFoundationToSlope`: applies the foundation `f` to the slope `s`, which it modifies.
///
/// Foundation and slope must be valid combined. Returns the increment to the tile Z coordinate.
pub(crate) fn apply_foundation_to_slope(f: Foundation, s: &mut Slope) -> i32 {
    if !is_foundation(f) {
        return 0;
    }

    if is_leveled_foundation(f) {
        let dz = 1 + i32::from(is_steep_slope(*s));
        *s = Slope::SLOPE_FLAT;
        return dz;
    }

    if f != Foundation::FOUNDATION_STEEP_BOTH && is_non_continuous_foundation(f) {
        *s = halftile_slope(*s, get_halftile_foundation_corner(f));
        return 0;
    }

    if is_special_rail_foundation(f) {
        *s = slope_with_three_corners_raised(opposite_corner(get_rail_foundation_corner(f)));
        return 0;
    }

    let dz = i32::from(is_steep_slope(*s));
    let highest_corner = get_highest_slope_corner(*s, || crate::services_assert::not_reached());

    *s = match f {
        Foundation::FOUNDATION_INCLINED_X => {
            if highest_corner == Corner::CORNER_W || highest_corner == Corner::CORNER_S {
                Slope::SLOPE_SW
            } else {
                Slope::SLOPE_NE
            }
        }
        Foundation::FOUNDATION_INCLINED_Y => {
            if highest_corner == Corner::CORNER_S || highest_corner == Corner::CORNER_E {
                Slope::SLOPE_SE
            } else {
                Slope::SLOPE_NW
            }
        }
        Foundation::FOUNDATION_STEEP_LOWER => slope_with_one_corner_raised(highest_corner),
        Foundation::FOUNDATION_STEEP_BOTH => {
            halftile_slope(slope_with_one_corner_raised(highest_corner), highest_corner)
        }
        _ => crate::services_assert::not_reached(),
    };
    dz
}

/// `ApplyFoundationToSlope`, for the C++ drawing.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_apply_foundation_to_slope(f: Foundation, s: &mut Slope) -> i32 {
    apply_foundation_to_slope(f, s)
}

/// `ApplyPixelFoundationToSlope` (`landscape.h`): applies a foundation to a slope.
///
/// Foundation and slope must be valid combined. `slope` is the slope to modify. Returns
/// the increment to the tile Z coordinate; the multiplication by `TILE_HEIGHT` is unsigned.
#[inline]
pub(crate) fn apply_pixel_foundation_to_slope(foundation: Foundation, slope: &mut Slope) -> u32 {
    apply_foundation_to_slope(foundation, slope)
        .cast_unsigned()
        .wrapping_mul(TILE_HEIGHT)
}

/// `TILE_UPDATE_FREQUENCY_LOG`: the logarithm of how many ticks it takes between tile
/// updates (log base 2).
pub(crate) const TILE_UPDATE_FREQUENCY_LOG: u32 = 8;
/// `TILE_UPDATE_FREQUENCY`: how many ticks it takes between tile updates (has to be a
/// power of 2).
pub(crate) const TILE_UPDATE_FREQUENCY: u32 = 1 << TILE_UPDATE_FREQUENCY_LOG;

/// `CallLandscapeTick`, in the state loop's `session`: the road context of `OnTick_Town` is
/// built in its native frame, and the `CCA_NEW_AI` post of `OnTick_Companies` can unwind.
/// The session's tables live for the process, and the ticks run serialized by the game-state
/// mutex.
#[allow(
    unsafe_code,
    reason = "the ticks over the session's process-lifetime tables"
)]
pub(crate) fn call_landscape_tick(
    session: &crate::session::Session<'_>,
) -> crate::session::Outcome {
    use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
    let s = session.services();
    {
        let mut storage = std::mem::MaybeUninit::uninit();
        // SAFETY: The game loop runs serialized by the game-state mutex; the guard drops at
        // the end of this block.
        let _framerate = unsafe {
            PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_LANDSCAPE)
        };

        let road = session.road_begin();
        // SAFETY: The session's tables and the frame's road context are live.
        unsafe {
            crate::town::tick_all(s.town, s.shared, road);
        }
        session.road_end();
        // SAFETY: The session's tables are live for the process.
        unsafe {
            crate::trees::tick(s.trees, s.shared);
            crate::station_service::on_tick_station(&*s.station, &*s.links, &*s.visits);
            crate::industry::on_tick_industry(session.world().industry);
        }
    }

    let mut companies = crate::company::Tick::default();
    while crate::company::on_tick_companies(s.company(), &mut companies) {
        session.post_ai()?;
    }
    crate::linkgraph_schedule::on_tick_link_graph(s.schedule(), s.company());
    Ok(())
}

#[cfg(test)]
mod water_edges_tests {
    #[test]
    fn visits_duplicates_in_original_order_and_stops_at_each_failure() {
        // Independent literal stream for a 2 by 3 map, including repeated corners.
        let expected = [
            (0, 0),
            (0, 3),
            (2, 0),
            (2, 3),
            (0, 0),
            (0, 3),
            (1, 0),
            (1, 3),
            (2, 0),
            (2, 3),
            (0, 1),
            (2, 1),
            (0, 2),
            (2, 2),
        ];
        for failure in 0..=expected.len() {
            for bad in [
                (crate::slope_type::Slope::SLOPE_W, 0),
                (crate::slope_type::Slope::SLOPE_FLAT, 8),
            ] {
                let mut observed = Vec::new();
                let success = super::scan_water_edges(2, 3, |x, y| {
                    let index = observed.len();
                    observed.push((x, y));
                    if index == failure {
                        bad
                    } else {
                        (crate::slope_type::Slope::SLOPE_FLAT, 0)
                    }
                });
                assert_eq!(success, failure == expected.len());
                assert_eq!(observed, expected[..(failure + 1).min(expected.len())]);
            }
        }
    }

    /// `IsMapSurroundedByWater` over a real map: one raised height on any corner or side of
    /// the map answers false, as does one on the row inside it, whose slope the edge tiles
    /// have; heights further in do not matter, and neither do flat edges above the sea. The
    /// freeform edges setting is not read.
    #[test]
    fn a_raised_height_on_the_edge_is_no_water_border() {
        use crate::tile_type::TileIndex;
        let map = crate::map_func::fixture::TestMap::new(6, 7);
        let at = |x: u32, y: u32| TileIndex::from_base(y * 64 + x);
        map.with_world(|w| {
            let raised = |tile| {
                crate::tile_map::set_tile_height(w, tile, 1);
                let water = super::is_map_surrounded_by_water(w);
                crate::tile_map::set_tile_height(w, tile, 0);
                water
            };
            assert!(super::is_map_surrounded_by_water(w));
            for (x, y) in [(0, 0), (0, 127), (63, 0), (63, 127)] {
                assert!(!raised(at(x, y)), "corner {x} {y}");
            }
            for (x, y) in [(32, 0), (32, 127), (0, 64), (63, 64), (32, 1), (1, 64)] {
                assert!(!raised(at(x, y)), "side {x} {y}");
            }
            for (x, y) in [(2, 2), (32, 64), (32, 126), (62, 64)] {
                assert!(raised(at(x, y)), "inside {x} {y}");
            }
            for tile in 0..64 * 128 {
                crate::tile_map::set_tile_height(w, TileIndex::from_base(tile), 1);
            }
            assert!(!super::is_map_surrounded_by_water(w));
        });
    }
}

#[cfg(test)]
mod slope_z_in_corner_tests {
    use crate::slope_type::{Corner, Slope};

    /// `GetSlopeZInCorner` is `(tileh & SlopeWithOneCornerRaised(corner)) != 0` plus
    /// `tileh == SteepSlope(corner)`: here the corner's bit and its steep slope, written
    /// out per corner from `slope_type.h`, for every slope without a halftile bit.
    #[test]
    fn every_continuous_slope_and_corner_matches_the_original() {
        // CORNER_W, CORNER_S, CORNER_E and CORNER_N.
        const CORNER_BIT: [u8; 4] = [0x01, 0x02, 0x04, 0x08];
        // SLOPE_STEEP_W, SLOPE_STEEP_S, SLOPE_STEEP_E and SLOPE_STEEP_N.
        const STEEP: [u8; 4] = [0x1b, 0x17, 0x1e, 0x1d];
        for tileh in 0..0x20_u8 {
            for corner in 0..4_u8 {
                let index = usize::from(corner);
                let expected =
                    i32::from(tileh & CORNER_BIT[index] != 0) + i32::from(tileh == STEEP[index]);
                assert_eq!(
                    super::get_slope_z_in_corner(
                        Slope::from_underlying(tileh),
                        Corner::from_underlying(corner)
                    ),
                    expected,
                    "slope {tileh:#04x} corner {corner}"
                );
            }
        }
    }

    /// The precondition: the slope must not be a halftile slope (`landscape.cpp:341`).
    /// Neither scenarios nor the rail autoslope callers reach it.
    #[test]
    fn a_halftile_slope_fails_the_original_assertion() {
        crate::services_assert::isolate_test!(isolate_test_record);
        assert_eq!(
            super::get_slope_z_in_corner(Slope::SLOPE_N, Corner::CORNER_N),
            1
        );
        assert_eq!(crate::services_assert::failure_count(), 0);
        // SLOPE_HALFTILE_N on SLOPE_N: the assertion fails once, and the value follows.
        assert_eq!(
            super::get_slope_z_in_corner(
                Slope::SLOPE_HALFTILE_N | Slope::SLOPE_N,
                Corner::CORNER_N
            ),
            1
        );
        assert_eq!(crate::services_assert::failure_count(), 1);
    }
}

#[cfg(test)]
mod partial_pixel_z_tests {
    //! Original-only `math-comparison.cpp` `GetPartialPixelZ` observations (#736 U).
    use crate::oracle;

    const ORACLE: &str = include_str!("landscape/partial-pixel-z-oracle.txt");
    const EDGE: [i32; 16] = [
        i32::MIN,
        i32::MIN + 1,
        i32::MIN + 16,
        -65536,
        -17,
        -2,
        -1,
        0,
        1,
        15,
        16,
        17,
        65536,
        i32::MAX - 16,
        i32::MAX - 1,
        i32::MAX,
    ];

    /// The probe's `DefinedHeightInput`: skip inputs whose executed signed C++ arithmetic
    /// overflows (equivalence is defined only for defined C++ operations).
    fn defined(x: i32, y: i32, corners: u8) -> bool {
        let fits = |v: i64| i32::try_from(v).is_ok();
        let (x, y) = (i64::from(x), i64::from(y));
        let sum = x + y;
        if corners & 0x20 != 0 {
            let corner = (corners >> 6) & 3;
            if corner & 1 != 0 && !fits(sum) {
                return false;
            }
            let leveled = match corner {
                0 => x > y,
                1 => sum >= 16,
                2 => x <= y,
                _ => sum < 16,
            };
            if leveled {
                return true;
            }
        }
        let east = || fits(1 + y) && fits(1 + y - x);
        let west = || fits(x - y);
        let south = || fits(1 + x) && fits(1 + sum);
        match corners & !0xe0 {
            0x08 | 0x07 => fits(sum),
            0x02 | 0x0d | 0x0a => fits(sum) && (sum < 16 || south()),
            0x04 => y < x || east(),
            0x0b => x >= y || east(),
            0x01 => x < y || west(),
            0x0e => y >= x || west(),
            0x05 => {
                if x >= y {
                    west()
                } else {
                    east()
                }
            }
            0x06 => fits(1 + y),
            0x03 => fits(1 + x),
            0x17 => south(),
            _ => true,
        }
    }

    fn rows(xs: &[i32], ys: &[i32], stride: usize) -> Vec<(String, Vec<u64>, usize)> {
        let mut rows = Vec::new();
        for corners in 0..=u8::MAX {
            for &x in xs {
                let row: Vec<u64> = ys
                    .iter()
                    .filter(|&&y| defined(x, y, corners))
                    // The production export; u64::MAX reaches the adapter's NOT_REACHED.
                    .map(|&y| super::openttd_rust_get_partial_pixel_z(x, y, corners))
                    .collect();
                if !row.is_empty() {
                    rows.push((format!("corners {corners:#04x} x {x}"), row, stride));
                }
            }
        }
        rows
    }

    #[test]
    fn partial_pixel_z_matches_original_extended_grid_and_edges() {
        let o = oracle::parse(ORACLE);
        let grid: Vec<i32> = (-32..=32).collect();
        assert_eq!(
            oracle::check_rows(&o, "height-grid", rows(&grid, &grid, 2)),
            16640
        );
        oracle::check_rows(&o, "height-edge", rows(&EDGE, &EDGE, 1));
    }
}

#[cfg(test)]
mod foundation_tests {
    use super::*;

    /// A slope, the height and the new slope, for each slope of a foundation.
    type Rows = &'static [(u8, i32, u8)];

    /// The slopes of a tile: flat, those with raised corners and the four steep ones.
    fn slopes() -> impl Iterator<Item = u8> {
        (0..16).chain([23, 27, 29, 30])
    }
    /// The slope and the height that `ApplyFoundationToSlope` gives.
    fn applied(f: u8, slope: u8) -> (i32, u8) {
        let mut s = Slope::from_underlying(slope);
        let z = apply_foundation_to_slope(Foundation::from_underlying(f), &mut s);
        (z, s.to_underlying())
    }

    /// `ApplyFoundationToSlope` of every foundation over its valid slopes, as the original's body
    /// computed them: the slope, the height and the new slope for the foundations that take one
    /// raised corner, and a rule for the others, which take every slope.
    #[test]
    fn every_foundation_changes_its_slopes_as_the_original_does() {
        #[rustfmt::skip]
        const ONE_CORNER: [(u8, Rows); 4] = [
            (2, &[(1, 0, 3), (2, 0, 3), (4, 0, 12), (8, 0, 12), (23, 1, 3), (27, 1, 3), (29, 1, 12), (30, 1, 12)]),
            (3, &[(1, 0, 9), (2, 0, 6), (4, 0, 6), (8, 0, 9), (23, 1, 6), (27, 1, 9), (29, 1, 9), (30, 1, 6)]),
            (4, &[(1, 0, 1), (2, 0, 2), (4, 0, 4), (8, 0, 8), (23, 1, 2), (27, 1, 1), (29, 1, 8), (30, 1, 4)]),
            (5, &[(1, 0, 33), (2, 0, 98), (4, 0, 164), (8, 0, 232), (23, 1, 98), (27, 1, 33), (29, 1, 232), (30, 1, 164)]),
        ];
        for (f, rows) in ONE_CORNER {
            for &(slope, z, new) in rows {
                assert_eq!(applied(f, slope), (z, new), "{f} {slope}");
            }
        }
        for slope in slopes() {
            let steep = i32::from(slope >= 16);
            assert_eq!(applied(0, slope), (0, slope), "none {slope}");
            assert_eq!(applied(1, slope), (1 + steep, 0), "leveled {slope}");
            // The west, south, east and north corners' half tile bits.
            for (f, halftile) in (6..).zip([32, 96, 160, 224]) {
                assert_eq!(applied(f, slope), (0, slope | halftile), "{f} {slope}");
            }
            // The three other corners of the west, south, east and north ones' opposites.
            for (f, new) in (10..).zip([11, 7, 14, 13]) {
                assert_eq!(applied(f, slope), (0, new), "{f} {slope}");
            }
        }
    }
}
