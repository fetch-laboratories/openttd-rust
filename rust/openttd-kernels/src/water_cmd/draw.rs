/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing water tiles (`water_cmd.cpp`): the sea, canals and rivers with their edges, coasts,
//! locks and ship depots.

use crate::bridge_type::{BridgePillarFlag, BridgePillarFlags};
use crate::company_func::{get_company_palette, local_company};
use crate::direction_func::diag_dir_to_axis;
use crate::direction_type::{Axis, Direction};
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::map_func::World;
use crate::newgrf::CanalFeature;
use crate::newgrf_canal::{
    CanalFeatureFlag, get_canal_sprite, get_canal_sprite_offset, water_feature,
};
use crate::services_assert::{native_assert, not_reached, shared};
use crate::slope_func::is_halftile_slope;
use crate::slope_type::Slope;
use crate::sprite::{DrawTileSeqStruct, draw_orig_tile_seq_in_gui};
use crate::sprites::{
    PAL_NONE, SPR_CANAL_DIKES_BASE, SPR_CANALS_BASE, SPR_FLAT_WATER_TILE, SPR_LOCK_BASE,
    SPR_SHORE_BASE, SPR_WATER_SLOPE_X_DOWN, SPR_WATER_SLOPE_X_UP, SPR_WATER_SLOPE_Y_DOWN,
    SPR_WATER_SLOPE_Y_UP,
};
use crate::table::water_land::{LOCK_DISPLAY_DATA, SHIPDEPOT_DISPLAY_DATA};
use crate::tile_cmd::TileInfo;
use crate::tile_type::TileIndex;
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::tunnelbridge_cmd::draw::draw_bridge_middle;
use crate::viewport::sprites::{add_sortable_sprite_to_draw, draw_tile_ground};
use crate::water::is_watered_tile;
use crate::water_map::{DepotPart, LockPart, WaterClass, WaterTileType};

/// `DrawWaterSprite`: draw a water sprite, potentially with a NewGRF-modified sprite offset.
/// `base` is the sprite base, `offset` the sprite offset, `feature` the type of sprite that is
/// drawn and `tile` the tile index to draw.
fn draw_water_sprite(
    world: &World<'_>,
    base: SpriteID,
    mut offset: u32,
    feature: CanalFeature,
    tile: TileIndex,
) {
    if base != SPR_FLAT_WATER_TILE {
        // Only call offset callback if the sprite is NewGRF-provided.
        offset = get_canal_sprite_offset(world, feature, tile, offset);
    }
    draw_tile_ground(base.wrapping_add(offset), PAL_NONE);
}

/// `DrawWaterEdges`: draw canal or river edges. `canal` is true if canal edges should be drawn,
/// false for river edges, `offset` the sprite offset and `tile` the tile to draw.
fn draw_water_edges(world: &World<'_>, canal: bool, offset: u32, tile: TileIndex) {
    let feature;
    let mut base;
    if canal {
        feature = CanalFeature::CF_DIKES;
        base = get_canal_sprite(world, CanalFeature::CF_DIKES, tile);
        if base == 0 {
            base = SPR_CANAL_DIKES_BASE;
        }
    } else {
        feature = CanalFeature::CF_RIVER_EDGE;
        base = get_canal_sprite(world, CanalFeature::CF_RIVER_EDGE, tile);
        if base == 0 {
            return; // Don't draw if no sprites provided.
        }
    }

    let watered =
        |x, y, from| is_watered_tile(world, world.dimensions.tile_add_xy(tile, x, y), from);
    let draw = |edge: u32| draw_water_sprite(world, base, offset.wrapping_add(edge), feature, tile);

    // determine the edges around with water.
    let wa = u8::from(watered(-1, 0, Direction::DIR_SW))
        | u8::from(watered(0, 1, Direction::DIR_NW)) << 1
        | u8::from(watered(1, 0, Direction::DIR_NE)) << 2
        | u8::from(watered(0, -1, Direction::DIR_SE)) << 3;

    if wa & 1 == 0 {
        draw(0);
    }
    if wa & 2 == 0 {
        draw(1);
    }
    if wa & 4 == 0 {
        draw(2);
    }
    if wa & 8 == 0 {
        draw(3);
    }

    // right corner
    match wa & 0x03 {
        0 => draw(4),
        3 if !watered(-1, 1, Direction::DIR_W) => draw(8),
        _ => {}
    }

    // bottom corner
    match wa & 0x06 {
        0 => draw(5),
        6 if !watered(1, 1, Direction::DIR_N) => draw(9),
        _ => {}
    }

    // left corner
    match wa & 0x0C {
        0 => draw(6),
        12 if !watered(1, -1, Direction::DIR_E) => draw(10),
        _ => {}
    }

    // upper corner
    match wa & 0x09 {
        0 => draw(7),
        9 if !watered(-1, -1, Direction::DIR_S) => draw(11),
        _ => {}
    }
}

/// `DrawSeaWater`: draw a plain sea water tile with no edges
fn draw_sea_water() {
    draw_tile_ground(SPR_FLAT_WATER_TILE, PAL_NONE);
}

/// `DrawCanalWater`: draw a canal styled water tile with dikes around
fn draw_canal_water(world: &World<'_>, tile: TileIndex) {
    let mut image = SPR_FLAT_WATER_TILE;
    if water_feature(CanalFeature::CF_WATERSLOPE).has_flag(CanalFeatureFlag::CFF_HAS_FLAT_SPRITE) {
        // First water slope sprite is flat water.
        image = get_canal_sprite(world, CanalFeature::CF_WATERSLOPE, tile);
        if image == 0 {
            image = SPR_FLAT_WATER_TILE;
        }
    }
    draw_water_sprite(world, image, 0, CanalFeature::CF_WATERSLOPE, tile);

    draw_water_edges(world, true, 0, tile);
}

/// The sprites of [`draw_water_tile_struct`].
struct WaterTileStyle {
    /// Base sprite.
    base: SpriteID,
    /// Additional sprite offset.
    offset: u32,
    /// Palette to use.
    palette: PaletteID,
    /// The feature whose callback changes the offsets, or `CF_END` for none.
    feature: CanalFeature,
}

/// `DrawWaterTileStruct`: draw a build sprite sequence for water tiles.
/// If buildings are invisible, nothing will be drawn.
fn draw_water_tile_struct(
    world: &World<'_>,
    ti: &TileInfo,
    seq: &[DrawTileSeqStruct],
    style: &WaterTileStyle,
) {
    // Don't draw if buildings are invisible.
    if is_invisibility_set(TransparencyOption::TO_BUILDINGS) {
        return;
    }

    for dtss in seq {
        let mut tile_offs = style.offset + dtss.image.sprite;
        if style.feature < CanalFeature::CF_END {
            tile_offs = get_canal_sprite_offset(world, style.feature, ti.tile, tile_offs);
        }
        add_sortable_sprite_to_draw(
            style.base.wrapping_add(tile_offs),
            style.palette,
            ti.position(),
            &dtss.bounds(),
            is_transparency_set(TransparencyOption::TO_BUILDINGS),
            None,
        );
    }
}

/// `DrawWaterLock`: draw a lock tile.
fn draw_water_lock(world: &World<'_>, ti: &TileInfo) {
    let part = world.get_lock_part(ti.tile);
    let direction = world.get_lock_direction(ti.tile);
    let dts = &LOCK_DISPLAY_DATA[usize::from(part.to_underlying())]
        [usize::from(direction.to_underlying())];

    // Draw ground sprite.
    let mut image = dts.ground.sprite;

    let mut water_base = get_canal_sprite(world, CanalFeature::CF_WATERSLOPE, ti.tile);
    if water_base == 0 {
        // Use default sprites.
        water_base = SPR_CANALS_BASE;
    } else if water_feature(CanalFeature::CF_WATERSLOPE)
        .has_flag(CanalFeatureFlag::CFF_HAS_FLAT_SPRITE)
    {
        // NewGRF supplies a flat sprite as first sprite.
        if image == SPR_FLAT_WATER_TILE {
            image = water_base;
        } else {
            image += 1;
        }
    }

    if image < 5 {
        image = image.wrapping_add(water_base);
    }
    draw_tile_ground(image, PAL_NONE);

    // Draw structures.
    let mut zoffs = 0;
    let mut base = get_canal_sprite(world, CanalFeature::CF_LOCKS, ti.tile);

    if base == 0 {
        // If no custom graphics, use defaults.
        base = SPR_LOCK_BASE;
        let z_threshold = if part == LockPart::Upper { 8 } else { 0 };
        zoffs = if ti.z > z_threshold { 24 } else { 0 };
    }

    let style = WaterTileStyle {
        base,
        offset: zoffs,
        palette: PAL_NONE,
        feature: CanalFeature::CF_LOCKS,
    };
    draw_water_tile_struct(world, ti, dts.seq, &style);
}

/// `DrawWaterDepot`: draw a ship depot tile.
fn draw_water_depot(world: &World<'_>, ti: &TileInfo) {
    draw_water_class_ground(world, ti.tile, ti.tileh);
    let axis = world.get_ship_depot_axis(ti.tile);
    let part = world.get_ship_depot_part(ti.tile);
    let dts = &SHIPDEPOT_DISPLAY_DATA[usize::from(axis.to_underlying())]
        [usize::from(part.to_underlying())];
    let style = WaterTileStyle {
        base: 0,
        offset: 0,
        palette: get_company_palette(world.owner(ti.tile)),
        feature: CanalFeature::CF_END,
    };
    draw_water_tile_struct(world, ti, dts.seq, &style);
}

/// `DrawRiverWater`.
fn draw_river_water(world: &World<'_>, tile: TileIndex, tileh: Slope) {
    let mut image = SPR_FLAT_WATER_TILE;
    let mut offset = 0;
    let mut edges_offset = 0;

    let has_flat_sprite =
        water_feature(CanalFeature::CF_RIVER_SLOPE).has_flag(CanalFeatureFlag::CFF_HAS_FLAT_SPRITE);
    if tileh != Slope::SLOPE_FLAT || has_flat_sprite {
        image = get_canal_sprite(world, CanalFeature::CF_RIVER_SLOPE, tile);
        if image == 0 {
            image = match tileh {
                Slope::SLOPE_NW => SPR_WATER_SLOPE_Y_DOWN,
                Slope::SLOPE_SW => SPR_WATER_SLOPE_X_UP,
                Slope::SLOPE_SE => SPR_WATER_SLOPE_Y_UP,
                Slope::SLOPE_NE => SPR_WATER_SLOPE_X_DOWN,
                _ => SPR_FLAT_WATER_TILE,
            };
        } else {
            // Flag bit 0 indicates that the first sprite is flat water.
            let first = u32::from(has_flat_sprite);

            (offset, edges_offset) = match tileh {
                Slope::SLOPE_SE => (first, 12),
                Slope::SLOPE_NE => (first + 1, 24),
                Slope::SLOPE_SW => (first + 2, 36),
                Slope::SLOPE_NW => (first + 3, 48),
                _ => (0, 0),
            };

            offset = get_canal_sprite_offset(world, CanalFeature::CF_RIVER_SLOPE, tile, offset);
        }
    }

    draw_tile_ground(image.wrapping_add(offset), PAL_NONE);

    // Draw river edges if available.
    draw_water_edges(world, false, edges_offset, tile);
}

/// `DrawShoreTile`.
pub(crate) fn draw_shore_tile(tileh: Slope) {
    /// Converts the enum Slope into an offset based on `SPR_SHORE_BASE`.
    /// This allows to calculate the proper sprite to display for this Slope
    static TILEH_TO_SHORESPRITE: [u8; 32] = [
        0, 1, 2, 3, 4, 16, 6, 7, 8, 9, 17, 11, 12, 13, 14, 0, //
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 10, 15, 0,
    ];

    native_assert!(!is_halftile_slope(tileh)); // Halftile slopes need to get handled earlier.
    native_assert!(tileh != Slope::SLOPE_FLAT); // Shore is never flat

    // No suitable sprites for current flooding behaviour
    native_assert!((tileh != Slope::SLOPE_EW) && (tileh != Slope::SLOPE_NS));

    let offset = TILEH_TO_SHORESPRITE[usize::from(tileh.to_underlying())];
    draw_tile_ground(SPR_SHORE_BASE + SpriteID::from(offset), PAL_NONE);
}

/// `DrawWaterClassGround(ti)`, of which it reads the tile and the slope alone.
pub(crate) fn draw_water_class_ground(world: &World<'_>, tile: TileIndex, tileh: Slope) {
    match world.get_water_class(tile) {
        WaterClass::Sea => draw_sea_water(),
        WaterClass::Canal => draw_canal_water(world, tile),
        WaterClass::River => draw_river_water(world, tile, tileh),
        _ => not_reached(),
    }
}

/// Draw the ground sprite of a `NewGRF` layout on a tile that may stand on water.
///
/// If the ground sprite is the default flat water sprite, draw also canal/river borders. Do not do
/// this if the tile's `WaterClass` is 'land'. `draw_water` does the same for another ground sprite.
pub(crate) fn draw_newgrf_ground_sprite(
    world: &World<'_>,
    ti: &TileInfo,
    ground: PalSpriteID,
    draw_water: bool,
) {
    if (ground.sprite == SPR_FLAT_WATER_TILE || draw_water) && world.is_tile_on_water(ti.tile) {
        draw_water_class_ground(world, ti.tile, ti.tileh);
    } else {
        draw_tile_ground(ground.sprite, ground.pal);
    }
}

/// `DrawWaterClassGround`, for the C++ drawing.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_water_class_ground(tile: TileIndex, tileh: Slope) {
    draw_water_class_ground(&World::new(shared()), tile, tileh);
}

/// `DrawTile_Water`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_water(world: &World<'_>, ti: &TileInfo) {
    match world.get_water_tile_type(ti.tile) {
        WaterTileType::Clear => {
            draw_water_class_ground(world, ti.tile, ti.tileh);
            /* A plain water tile can be traversed in any direction, so setting blocked pillars
             * here would mean all bridges with edges would have no pillars above water. Instead
             * prefer current behaviour of ships passing through. */
            draw_bridge_middle(world, ti, BridgePillarFlags::EMPTY);
        }

        WaterTileType::Coast => {
            draw_shore_tile(ti.tileh);
            draw_bridge_middle(world, ti, BridgePillarFlags::EMPTY);
        }

        WaterTileType::Lock => {
            draw_water_lock(world, ti);
            let axis = diag_dir_to_axis(world.get_lock_direction(ti.tile));
            let (a, b) = if axis == Axis::AXIS_X {
                (BridgePillarFlag::EdgeNE, BridgePillarFlag::EdgeSW)
            } else {
                (BridgePillarFlag::EdgeNW, BridgePillarFlag::EdgeSE)
            };
            draw_bridge_middle(world, ti, BridgePillarFlags::EMPTY.set(a).set(b));
        }

        WaterTileType::Depot => draw_water_depot(world, ti),

        _ => {}
    }
}

/// `DrawShipDepotSprite`: draw a part of a ship depot in a window.
fn draw_ship_depot_sprite(x: i32, y: i32, axis: Axis, part: DepotPart) {
    let dts = &SHIPDEPOT_DISPLAY_DATA[usize::from(axis.to_underlying())]
        [usize::from(part.to_underlying())];

    draw_sprite(dts.ground.sprite, dts.ground.pal, x, y, None, gui_zoom());
    draw_orig_tile_seq_in_gui(x, y, dts, get_company_palette(local_company(shared())));
}

/// `DrawShipDepotSprite`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_ship_depot_sprite(x: i32, y: i32, axis: Axis, part: DepotPart) {
    draw_ship_depot_sprite(x, y, axis, part);
}
