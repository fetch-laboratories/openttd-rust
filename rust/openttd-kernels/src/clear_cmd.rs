/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing and describing clear tiles (`clear_cmd.cpp`). The commands and the tile loop of clear land are in
//! [`crate::ground`].

use crate::bitmath_func::gb;
use crate::bridge_type::BridgePillarFlags;
use crate::clear_map::{ClearGround, ClearTile, FieldTile};
use crate::direction_type::DiagDirection;
use crate::landscape::get_slope_pixel_z_in_corner;
use crate::map_func::World;
use crate::newgrf::{GrfMiscBit, has_grf_misc_bit};
use crate::slope_func::{get_slope_max_pixel_z, slope_to_sprite_offset};
use crate::slope_type::{Corner, Slope};
use crate::sprite::{Coord3D, SpriteBounds, TILE_SIZE_EXTENT};
use crate::sprites::{
    PAL_NONE, SPR_FLAT_BARE_LAND, SPR_FLAT_ROCKY_LAND_1, SPR_FLAT_ROCKY_LAND_2,
    SPR_FLAT_ROUGH_LAND, SPR_OVERLAY_ROCKS_BASE,
};
use crate::strings_type::StringID;
use crate::table::clear_land::{
    CLEAR_LAND_FENCE_SPRITES, CLEAR_LAND_SPRITES_FARMLAND, CLEAR_LAND_SPRITES_SNOW_DESERT,
    FENCE_MOD_BY_TILEH_NE, FENCE_MOD_BY_TILEH_NW, FENCE_MOD_BY_TILEH_SE, FENCE_MOD_BY_TILEH_SW,
    LANDSCAPE_CLEAR_SPRITES_ROUGH,
};
use crate::table::strings::{
    STR_EMPTY, STR_LAI_CLEAR_DESCRIPTION_BARE_LAND, STR_LAI_CLEAR_DESCRIPTION_DESERT,
    STR_LAI_CLEAR_DESCRIPTION_FIELDS, STR_LAI_CLEAR_DESCRIPTION_GRASS,
    STR_LAI_CLEAR_DESCRIPTION_ROCKS, STR_LAI_CLEAR_DESCRIPTION_ROUGH_LAND,
    STR_LAI_CLEAR_DESCRIPTION_SNOWY_GRASS, STR_LAI_CLEAR_DESCRIPTION_SNOWY_ROCKS,
    STR_LAI_CLEAR_DESCRIPTION_SNOWY_ROUGH_LAND,
};
use crate::tile_cmd::{TileDesc, TileInfo};
use crate::tile_map::tile_hash;
use crate::tile_type::TileIndex;
use crate::tunnelbridge_cmd::draw::draw_bridge_middle;
use crate::viewport::sprites::{
    add_sortable_sprite_to_draw, draw_tile_ground, end_sprite_combine, start_sprite_combine,
};

/// `DrawClearLandTile(ti, set)`, of which it reads the slope alone.
pub(crate) fn draw_clear_land_tile(tileh: Slope, set: u8) {
    draw_tile_ground(
        SPR_FLAT_BARE_LAND + slope_to_sprite_offset(tileh) + u32::from(set) * 19,
        PAL_NONE,
    );
}

/// `DrawClearLandTile`, for the C++ drawing.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_clear_land_tile(tileh: Slope, set: u8) {
    draw_clear_land_tile(tileh, set);
}

/// `TileHash(ti->x, ti->y)`.
fn hash(ti: &TileInfo) -> u32 {
    tile_hash(ti.x.cast_unsigned(), ti.y.cast_unsigned())
}

/// `DrawHillyLandTile`.
pub(crate) fn draw_hilly_land_tile(ti: &TileInfo) {
    let image = if ti.tileh == Slope::SLOPE_FLAT {
        LANDSCAPE_CLEAR_SPRITES_ROUGH[gb(hash(ti), 0, 3) as usize]
    } else {
        SPR_FLAT_ROUGH_LAND + slope_to_sprite_offset(ti.tileh)
    };
    draw_tile_ground(image, PAL_NONE);
}

/// `DrawClearLandFence`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original stores the pixel heights of a slope to the bytes of a SpriteBounds"
)]
fn draw_clear_land_fence(field: FieldTile<'_>, ti: &TileInfo) {
    /// `-static_cast<int>(TILE_SIZE)`.
    const BEHIND: i8 = -TILE_SIZE_EXTENT.cast_signed();

    // combine fences into one sprite object
    start_sprite_combine();

    let extent = Coord3D {
        x: TILE_SIZE_EXTENT,
        y: TILE_SIZE_EXTENT,
        z: 4 + get_slope_max_pixel_z(ti.tileh) as u8,
    };
    // Each side that can have a fence, its table, and where its fence stands in the tile.
    let sides = [
        (
            DiagDirection::DIAGDIR_NW,
            &FENCE_MOD_BY_TILEH_NW,
            (0, BEHIND),
            Corner::CORNER_W,
        ),
        (
            DiagDirection::DIAGDIR_NE,
            &FENCE_MOD_BY_TILEH_NE,
            (BEHIND, 0),
            Corner::CORNER_E,
        ),
        (
            DiagDirection::DIAGDIR_SW,
            &FENCE_MOD_BY_TILEH_SW,
            (0, 0),
            Corner::CORNER_S,
        ),
        (
            DiagDirection::DIAGDIR_SE,
            &FENCE_MOD_BY_TILEH_SE,
            (0, 0),
            Corner::CORNER_S,
        ),
    ];
    for (side, mod_by_tileh, (x, y), corner) in sides {
        let fence = field.get_fence(side);
        if fence != 0 {
            let z = get_slope_pixel_z_in_corner(ti.tileh, corner) as i8;
            let bounds = SpriteBounds {
                origin: Coord3D::default(),
                extent,
                offset: Coord3D { x, y, z },
            };
            let sprite = CLEAR_LAND_FENCE_SPRITES[fence as usize - 1]
                + u32::from(mod_by_tileh[usize::from(ti.tileh.to_underlying())]);
            add_sortable_sprite_to_draw(sprite, PAL_NONE, ti.position(), &bounds, false, None);
        }
    }

    end_sprite_combine();
}

/// `DrawTile_Clear`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_clear(world: &World<'_>, ti: &TileInfo) {
    let tile = ClearTile::new(world, ti.tile);
    let real_ground = tile.get_clear_ground();
    let ground = if tile.is_snow_tile() {
        ClearGround::CLEAR_SNOW
    } else {
        real_ground
    };
    let slope_offset = slope_to_sprite_offset(ti.tileh);

    match ground {
        ClearGround::CLEAR_GRASS => draw_clear_land_tile(ti.tileh, tile.get_clear_density()),

        ClearGround::CLEAR_ROUGH => draw_hilly_land_tile(ti),

        ClearGround::CLEAR_ROCKS => {
            let second = has_grf_misc_bit(GrfMiscBit::SecondRockyTileSet) && hash(ti) & 1 != 0;
            let base = if second {
                SPR_FLAT_ROCKY_LAND_2
            } else {
                SPR_FLAT_ROCKY_LAND_1
            };
            draw_tile_ground(base + slope_offset, PAL_NONE);
        }

        ClearGround::CLEAR_FIELDS => {
            let field = tile.field();
            let base = CLEAR_LAND_SPRITES_FARMLAND[field.get_field_type() as usize];
            draw_tile_ground(base + slope_offset, PAL_NONE);
            draw_clear_land_fence(field, ti);
        }

        ClearGround::CLEAR_SNOW => {
            let mut density = tile.get_clear_density();
            let base = CLEAR_LAND_SPRITES_SNOW_DESERT[usize::from(density)];
            draw_tile_ground(base + slope_offset, PAL_NONE);
            if real_ground == ClearGround::CLEAR_ROCKS {
                // There 4 levels of snowy overlay rocks, each with 19 sprites.
                density += 1;
                draw_tile_ground(
                    SPR_OVERLAY_ROCKS_BASE + u32::from(density) * 19 + slope_offset,
                    PAL_NONE,
                );
            }
        }

        ClearGround::CLEAR_DESERT => {
            let base = CLEAR_LAND_SPRITES_SNOW_DESERT[usize::from(tile.get_clear_density())];
            draw_tile_ground(base + slope_offset, PAL_NONE);
        }

        _ => {}
    }

    draw_bridge_middle(world, ti, BridgePillarFlags::EMPTY);
}

/// `GetTileDesc_Clear`.
pub(crate) fn get_tile_desc_clear(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    /// Each pair holds a normal and a snowy `ClearGround` description.
    const CLEAR_LAND_STR: [(StringID, StringID); 6] = [
        (
            STR_LAI_CLEAR_DESCRIPTION_GRASS,
            STR_LAI_CLEAR_DESCRIPTION_SNOWY_GRASS,
        ),
        (
            STR_LAI_CLEAR_DESCRIPTION_ROUGH_LAND,
            STR_LAI_CLEAR_DESCRIPTION_SNOWY_ROUGH_LAND,
        ),
        (
            STR_LAI_CLEAR_DESCRIPTION_ROCKS,
            STR_LAI_CLEAR_DESCRIPTION_SNOWY_ROCKS,
        ),
        (STR_LAI_CLEAR_DESCRIPTION_FIELDS, STR_EMPTY),
        (STR_EMPTY, STR_EMPTY), // `CLEAR_SNOW` does not appear in the map.
        (STR_LAI_CLEAR_DESCRIPTION_DESERT, STR_EMPTY),
    ];

    let clear = ClearTile::new(world, tile);
    if !clear.is_snow_tile()
        && clear.is_clear_ground(ClearGround::CLEAR_GRASS)
        && clear.get_clear_density() == 0
    {
        td.str = STR_LAI_CLEAR_DESCRIPTION_BARE_LAND;
    } else {
        let ground = usize::from(clear.get_clear_ground().to_underlying());
        let (name, snowy_name) = CLEAR_LAND_STR[ground];
        td.str = if clear.is_snow_tile() {
            snowy_name
        } else {
            name
        };
    }
    td.owner[0] = world.owner(tile);
}
