/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/track_land.h`: sprites to use and how to display them for train depot tiles.

use crate::direction_type::DiagDirection;
use crate::gfx_type::{PalSpriteID, SpriteID};
use crate::sprite::{Coord3D, DrawTileSeqStruct, DrawTileSprites};
use crate::sprites::{
    PAL_NONE, PALETTE_MODIFIER_COLOUR, SPR_FLAT_GRASS_TILE, SPR_RAIL_DEPOT_NE, SPR_RAIL_DEPOT_NW,
    SPR_RAIL_DEPOT_SE_1, SPR_RAIL_DEPOT_SE_2, SPR_RAIL_DEPOT_SW_1, SPR_RAIL_DEPOT_SW_2,
    SPR_RAIL_TRACK_X, SPR_RAIL_TRACK_Y,
};

/// The macro `TILE_SEQ_LINE`: an image without a palette in a sequence, from the sprite to draw,
/// its offset and its size. Every line of the table has the company's colour.
const fn tile_seq_line(img: SpriteID, dx: i8, dy: i8, sx: u8, sy: u8) -> DrawTileSeqStruct {
    DrawTileSeqStruct {
        origin: Coord3D { x: dx, y: dy, z: 0 },
        extent: Coord3D {
            x: sx,
            y: sy,
            z: 23,
        },
        offset: Coord3D { x: 0, y: 0, z: 0 },
        image: PalSpriteID {
            sprite: img | 1 << PALETTE_MODIFIER_COLOUR,
            pal: PAL_NONE,
        },
    }
}

/// A row of the tables: the ground sprite without palette, and the sequence of its child sprites.
const fn row(sprite: SpriteID, seq: &'static [DrawTileSeqStruct]) -> DrawTileSprites {
    DrawTileSprites {
        ground: PalSpriteID {
            sprite,
            pal: PAL_NONE,
        },
        seq,
    }
}

/// `_depot_gfx_NE`.
static DEPOT_GFX_NE: [DrawTileSeqStruct; 1] = [tile_seq_line(SPR_RAIL_DEPOT_NE, 2, 13, 13, 1)];

/// `_depot_gfx_SE`.
static DEPOT_GFX_SE: [DrawTileSeqStruct; 2] = [
    tile_seq_line(SPR_RAIL_DEPOT_SE_1, 2, 2, 1, 13),
    tile_seq_line(SPR_RAIL_DEPOT_SE_2, 13, 2, 1, 13),
];

/// `_depot_gfx_SW`.
static DEPOT_GFX_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line(SPR_RAIL_DEPOT_SW_1, 2, 2, 13, 1),
    tile_seq_line(SPR_RAIL_DEPOT_SW_2, 2, 13, 13, 1),
];

/// `_depot_gfx_NW`.
static DEPOT_GFX_NW: [DrawTileSeqStruct; 1] = [tile_seq_line(SPR_RAIL_DEPOT_NW, 13, 2, 1, 13)];

/// A row for each `DiagDirection`.
type DepotTable = [DrawTileSprites; DiagDirection::DIAGDIR_END.to_underlying() as usize];

/// `_depot_gfx_table`.
pub(crate) static DEPOT_GFX_TABLE: DepotTable = [
    row(SPR_FLAT_GRASS_TILE, &DEPOT_GFX_NE),
    row(SPR_RAIL_TRACK_Y, &DEPOT_GFX_SE),
    row(SPR_RAIL_TRACK_X, &DEPOT_GFX_SW),
    row(SPR_FLAT_GRASS_TILE, &DEPOT_GFX_NW),
];

/// `_depot_invisible_gfx_table`.
pub(crate) static DEPOT_INVISIBLE_GFX_TABLE: DepotTable = [
    row(SPR_RAIL_TRACK_X, &DEPOT_GFX_NE),
    row(SPR_RAIL_TRACK_Y, &DEPOT_GFX_SE),
    row(SPR_RAIL_TRACK_X, &DEPOT_GFX_SW),
    row(SPR_RAIL_TRACK_Y, &DEPOT_GFX_NW),
];
