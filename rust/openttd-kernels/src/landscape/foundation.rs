/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Foundations (`landscape.cpp`): the walls that a tile shows, and drawing them.

use super::{apply_pixel_foundation_to_slope, get_foundation_pixel_slope};
use crate::direction_type::DiagDirection;
use crate::gfx_type::SpriteID;
use crate::map_func::World;
use crate::raw_field::write_field;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::slope_func::{
    get_halftile_foundation_corner, get_halftile_slope_corner, get_highest_slope_corner,
    get_rail_foundation_corner, is_foundation, is_halftile_slope, is_inclined_foundation,
    is_leveled_foundation, is_non_continuous_foundation, is_special_rail_foundation,
    is_steep_slope, remove_halftile_slope, slope_with_one_corner_raised,
    slope_with_three_corners_raised,
};
use crate::slope_type::{Corner, Foundation, Slope};
use crate::sprite::{Coord3D, SpriteBounds, TILE_HEIGHT_EXTENT, TILE_SIZE_EXTENT};
use crate::sprites::{
    HALFTILE_BLOCK_SIZE, PAL_NONE, SLOPES_INCLINED_OFFSET, SPR_FOUNDATION_BASE,
    SPR_HALFTILE_FOUNDATION_BASE, SPR_SLOPES_VIRTUAL_BASE, TRKFOUND_BLOCK_SIZE,
};
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TILE_HEIGHT, TileIndex};
use crate::viewport::sprites::{add_sortable_sprite_to_draw, offset_ground_sprite};
use crate::viewport::store_cur_ti;

/// `TILE_HEIGHT`, as the `int` of the heights.
const HEIGHT: i32 = TILE_HEIGHT.cast_signed();

/// `GetSlopePixelZOnEdge(tileh, edge, z1, z2)`: determine the Z height of the corners of a
/// specific tile edge.
///
/// If a tile has a non-continuous halftile foundation, a corner can have different heights wrt.
/// its edges.
///
/// Returns what the original adds to `z1`, the height of the first corner of the edge (near
/// corner wrt. the camera), and to `z2`, that of the second corner (far corner wrt. the camera).
pub(crate) fn get_slope_pixel_z_on_edge(tileh: Slope, edge: DiagDirection) -> (i32, i32) {
    type S = Slope;
    /*    corner     |          steep slope
     *  z1      z2   |       z1             z2        */
    static CORNERS: [[Slope; 4]; 4] = [
        [S::SLOPE_E, S::SLOPE_N, S::SLOPE_STEEP_E, S::SLOPE_STEEP_N], // DIAGDIR_NE, z1 = E, z2 = N
        [S::SLOPE_S, S::SLOPE_E, S::SLOPE_STEEP_S, S::SLOPE_STEEP_E], // DIAGDIR_SE, z1 = S, z2 = E
        [S::SLOPE_S, S::SLOPE_W, S::SLOPE_STEEP_S, S::SLOPE_STEEP_W], // DIAGDIR_SW, z1 = S, z2 = W
        [S::SLOPE_W, S::SLOPE_N, S::SLOPE_STEEP_W, S::SLOPE_STEEP_N], // DIAGDIR_NW, z1 = W, z2 = N
    ];
    let [corner1, corner2, steep1, steep2] = CORNERS[usize::from(edge.to_underlying())];
    let (mut z1, mut z2) = (0, 0);

    let halftile_test = if is_halftile_slope(tileh) {
        slope_with_one_corner_raised(get_halftile_slope_corner(tileh))
    } else {
        Slope::SLOPE_FLAT
    };
    if halftile_test == corner1 {
        z2 += HEIGHT; // The slope is non-continuous in z2. z2 is on the upper side.
    }
    if halftile_test == corner2 {
        z1 += HEIGHT; // The slope is non-continuous in z1. z1 is on the upper side.
    }

    if (tileh & corner1) != Slope::SLOPE_FLAT {
        z1 += HEIGHT; // z1 is raised
    }
    if (tileh & corner2) != Slope::SLOPE_FLAT {
        z2 += HEIGHT; // z2 is raised
    }
    if remove_halftile_slope(tileh) == steep1 {
        z1 += HEIGHT; // z1 is highest corner of a steep slope
    }
    if remove_halftile_slope(tileh) == steep2 {
        z2 += HEIGHT; // z2 is highest corner of a steep slope
    }
    (z1, z2)
}

/// `GetSlopePixelZOnEdge`, for the C++ drawing.
///
/// # Safety
/// `z1` and `z2` are the caller's two heights.
#[expect(unsafe_code, reason = "a C ABI export that adds to its results")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_slope_pixel_z_on_edge(
    tileh: Slope,
    edge: DiagDirection,
    z1: *mut i32,
    z2: *mut i32,
) {
    let (dz1, dz2) = get_slope_pixel_z_on_edge(tileh, edge);
    // SAFETY: This function's contract.
    unsafe {
        z1.write(z1.read().wrapping_add(dz1));
        z2.write(z2.read().wrapping_add(dz2));
    }
}

/// Whether an edge of a tile, which has `slope_here` at the height `z_here`, has a corner higher
/// than the tile beyond it, whose edge there is `edge_beyond`.
fn is_edge_higher(
    world: &World<'_>,
    (slope_here, z_here): (Slope, u32),
    edge_here: DiagDirection,
    beyond: TileIndex,
    edge_beyond: DiagDirection,
) -> bool {
    let heights = |z: i32, slope, edge| {
        let (z1, z2) = get_slope_pixel_z_on_edge(slope, edge);
        [z.wrapping_add(z1), z.wrapping_add(z2)]
    };
    let here = heights(z_here.cast_signed(), slope_here, edge_here);

    let (slope, z) = get_foundation_pixel_slope(world, beyond);
    let beyond = heights(z, slope, edge_beyond);

    here[1] > beyond[1] || here[0] > beyond[0]
}

/// `HasFoundationNW`.
fn has_foundation_nw(world: &World<'_>, tile: TileIndex, slope_here: Slope, z_here: u32) -> bool {
    is_edge_higher(
        world,
        (slope_here, z_here),
        DiagDirection::DIAGDIR_NW,
        world.dimensions.tile_add_xy(tile, 0, -1),
        DiagDirection::DIAGDIR_SE,
    )
}

/// `HasFoundationNE`.
fn has_foundation_ne(world: &World<'_>, tile: TileIndex, slope_here: Slope, z_here: u32) -> bool {
    is_edge_higher(
        world,
        (slope_here, z_here),
        DiagDirection::DIAGDIR_NE,
        world.dimensions.tile_add_xy(tile, -1, 0),
        DiagDirection::DIAGDIR_SW,
    )
}

/// `HasFoundationNW`, for the C++ drawing.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_has_foundation_nw(tile: TileIndex, slope: Slope, z: u32) -> u8 {
    u8::from(has_foundation_nw(&World::new(shared()), tile, slope, z))
}

/// `HasFoundationNE`, for the C++ drawing.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_has_foundation_ne(tile: TileIndex, slope: Slope, z: u32) -> u8 {
    u8::from(has_foundation_ne(&World::new(shared()), tile, slope, z))
}

/// Add the sprite of a foundation at its tile.
fn add_foundation_sprite(image: SpriteID, ti: &TileInfo, bounds: &SpriteBounds) {
    add_sortable_sprite_to_draw(image, PAL_NONE, ti.position(), bounds, false, None);
}

/// The box of a foundation of the whole tile, at a height.
const fn whole_tile(z: i8) -> SpriteBounds {
    SpriteBounds {
        origin: Coord3D { x: 0, y: 0, z },
        extent: Coord3D {
            x: TILE_SIZE_EXTENT,
            y: TILE_SIZE_EXTENT,
            z: TILE_HEIGHT_EXTENT - 1,
        },
        offset: Coord3D { x: 0, y: 0, z: 0 },
    }
}

/// Draw an inclined foundation, which is of one axis, on a slope with a highest corner.
fn draw_inclined_foundation(
    inclined_base: SpriteID,
    highest_corner: Corner,
    f: Foundation,
    ti: &TileInfo,
) {
    let along_y = f == Foundation::FOUNDATION_INCLINED_Y;
    let inclined = highest_corner.to_underlying() * 2 + u8::from(along_y);

    let mut bounds = SpriteBounds {
        extent: Coord3D {
            x: 1,
            y: 1,
            z: TILE_HEIGHT_EXTENT,
        },
        ..SpriteBounds::default()
    };
    if f == Foundation::FOUNDATION_INCLINED_X {
        bounds.extent.x = TILE_SIZE_EXTENT;
    }
    if along_y {
        bounds.extent.y = TILE_SIZE_EXTENT;
    }
    add_foundation_sprite(inclined_base + SpriteID::from(inclined), ti, &bounds);
    offset_ground_sprite(0, 0);
}

/// Draw a halftile foundation at a corner, whose box begins at the height `z`.
fn draw_halftile_foundation(halftile_base: SpriteID, corner: Corner, z: i8, ti: &TileInfo) {
    const HALF: u8 = TILE_SIZE_EXTENT / 2;
    let bounding = |near| if near { HALF.cast_signed() } else { 0 };
    let x_bb = bounding(corner == Corner::CORNER_W || corner == Corner::CORNER_S);
    let y_bb = bounding(corner == Corner::CORNER_S || corner == Corner::CORNER_E);

    let bounds = SpriteBounds {
        origin: Coord3D {
            x: x_bb,
            y: y_bb,
            z,
        },
        extent: Coord3D {
            x: HALF,
            y: HALF,
            z: TILE_HEIGHT_EXTENT - 1,
        },
        offset: Coord3D::default(),
    };
    let image = halftile_base + SpriteID::from(corner.to_underlying());
    add_foundation_sprite(image, ti, &bounds);
    /* Reposition ground sprite back to original position after bounding box change above. This is
     * similar to RemapCoords() but without zoom scaling. */
    let (x_bb, y_bb) = (i32::from(x_bb), i32::from(y_bb));
    offset_ground_sprite(-((y_bb - x_bb) * 2), -(y_bb + x_bb));
}

/// `DrawFoundation`: draw foundation `f` at tile `ti`, the caller's copy of `_cur_ti`. Updates
/// both.
///
/// The ground sprites that follow a clipped foundation take their place from `_cur_ti`, and so
/// does the selection.
pub(crate) fn draw_foundation(world: &World<'_>, ti: &mut TileInfo, f: Foundation) {
    if !is_foundation(f) {
        return;
    }

    draw_foundation_at(world, ti, f);
    store_cur_ti(*ti);
}

/// The body of `DrawFoundation` for a foundation that is not `FOUNDATION_NONE`. Updates `ti`
/// alone.
#[inline(never)] // Callgrind names it.
fn draw_foundation_at(world: &World<'_>, ti: &mut TileInfo, f: Foundation) {
    const LOWER: i8 = -TILE_HEIGHT_EXTENT.cast_signed();

    // Two part foundations must be drawn separately
    native_assert!(f != Foundation::FOUNDATION_STEEP_BOTH);

    let mut sprite_block = 0;
    let (slope, z) = get_foundation_pixel_slope(world, ti.tile);

    /* Select the needed block of foundations sprites
     * Block 0: Walls at NW and NE edge
     * Block 1: Wall  at        NE edge
     * Block 2: Wall  at NW        edge
     * Block 3: No walls at NW or NE edge
     */
    if !has_foundation_nw(world, ti.tile, slope, z.cast_unsigned()) {
        sprite_block += 1;
    }
    if !has_foundation_ne(world, ti.tile, slope, z.cast_unsigned()) {
        sprite_block += 2;
    }

    // Use the original slope sprites if NW and NE borders should be visible
    let block = SPR_SLOPES_VIRTUAL_BASE + sprite_block * SpriteID::from(TRKFOUND_BLOCK_SIZE);
    let leveled_base = if sprite_block == 0 {
        SPR_FOUNDATION_BASE
    } else {
        block
    };
    let inclined_base = block + SpriteID::from(SLOPES_INCLINED_OFFSET);
    let halftile_base =
        SPR_HALFTILE_FOUNDATION_BASE + sprite_block * SpriteID::from(HALFTILE_BLOCK_SIZE);
    let leveled = |slope: Slope| leveled_base + SpriteID::from(slope.to_underlying());

    if is_steep_slope(ti.tileh) {
        if !is_non_continuous_foundation(f) {
            // Lower part of foundation
            let lower = ti.tileh & Slope::SLOPE_STEEP.complement();
            add_foundation_sprite(leveled(lower), ti, &const { whole_tile(0) });
        }

        let highest_corner = get_highest_slope_corner(ti.tileh, || not_reached());
        apply_to_tile(ti, f);

        if is_inclined_foundation(f) {
            // inclined foundation
            draw_inclined_foundation(inclined_base, highest_corner, f, ti);
        } else if is_leveled_foundation(f) {
            let image = leveled(slope_with_one_corner_raised(highest_corner));
            add_foundation_sprite(image, ti, &const { whole_tile(LOWER) });
            offset_ground_sprite(0, -HEIGHT);
        } else if f == Foundation::FOUNDATION_STEEP_LOWER {
            // one corner raised
            offset_ground_sprite(0, -HEIGHT);
        } else {
            // halftile foundation
            draw_halftile_foundation(halftile_base, highest_corner, -LOWER, ti);
        }
    } else {
        if is_leveled_foundation(f) {
            // leveled foundation
            add_foundation_sprite(leveled(ti.tileh), ti, &const { whole_tile(0) });
            offset_ground_sprite(0, -HEIGHT);
        } else if is_non_continuous_foundation(f) {
            // halftile foundation
            draw_halftile_foundation(halftile_base, get_halftile_foundation_corner(f), 0, ti);
        } else if is_special_rail_foundation(f) {
            // anti-zig-zag foundation
            let corner = get_rail_foundation_corner(f);
            let spr = if ti.tileh == Slope::SLOPE_NS || ti.tileh == Slope::SLOPE_EW {
                // half of leveled foundation under track corner
                leveled(slope_with_three_corners_raised(corner))
            } else {
                // tile-slope = sloped along X/Y, foundation-slope = three corners raised
                let along_x = ti.tileh == Slope::SLOPE_SW || ti.tileh == Slope::SLOPE_NE;
                inclined_base + 2 * SpriteID::from(corner.to_underlying()) + u32::from(along_x)
            };
            add_foundation_sprite(spr, ti, &const { whole_tile(0) });
            offset_ground_sprite(0, 0);
        } else {
            // inclined foundation
            let highest_corner = get_highest_slope_corner(ti.tileh, || not_reached());
            draw_inclined_foundation(inclined_base, highest_corner, f, ti);
        }
        apply_to_tile(ti, f);
    }
}

/// `ti->z += ApplyPixelFoundationToSlope(f, ti->tileh)`.
fn apply_to_tile(ti: &mut TileInfo, f: Foundation) {
    let dz = apply_pixel_foundation_to_slope(f, &mut ti.tileh);
    ti.z = ti.z.wrapping_add_unsigned(dz);
}

/// `DrawFoundation`, for the C++ drawing.
///
/// # Safety
/// `ti` is the caller's tile. It may be `_cur_ti`, to which no reference is formed.
#[expect(unsafe_code, reason = "a C ABI export that updates the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_foundation(ti: *mut TileInfo, f: Foundation) {
    if !is_foundation(f) {
        return;
    }
    // SAFETY: This function's contract.
    let mut tile = unsafe { ti.read() };
    draw_foundation_at(&World::new(shared()), &mut tile, f);
    write_field!(ti, z, tile.z);
    write_field!(ti, tileh, tile.tileh);
}

#[cfg(test)]
mod tests;
