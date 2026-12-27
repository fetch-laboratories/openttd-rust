/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/road_land.h`: sprite constructs for road depots, level crossings, wires and the lamps and
//! trees along a road.

use crate::direction_type::DiagDirection;
use crate::gfx_type::{PalSpriteID, SpriteID};
use crate::sprite::{Coord3D, DrawTileSeqStruct, DrawTileSprites};
use crate::sprites::{PAL_NONE, PALETTE_MODIFIER_COLOUR};

/// The macro `TILE_SEQ_LINE`: an image without a palette in a sequence, from the sprite to draw, its
/// offset and its size.
const fn tile_seq_line(sprite: SpriteID, dx: i8, dy: i8, sx: u8, sy: u8) -> DrawTileSeqStruct {
    DrawTileSeqStruct {
        origin: Coord3D { x: dx, y: dy, z: 0 },
        extent: Coord3D {
            x: sx,
            y: sy,
            z: 20,
        },
        offset: Coord3D { x: 0, y: 0, z: 0 },
        image: PalSpriteID {
            sprite,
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

/// `_road_depot_NE`.
static ROAD_DEPOT_NE: [DrawTileSeqStruct; 1] = [tile_seq_line(
    0x584 | 1 << PALETTE_MODIFIER_COLOUR,
    0,
    15,
    16,
    1,
)];

/// `_road_depot_SE`.
static ROAD_DEPOT_SE: [DrawTileSeqStruct; 2] = [
    tile_seq_line(0x580 | 1 << PALETTE_MODIFIER_COLOUR, 0, 0, 1, 16),
    tile_seq_line(0x581 | 1 << PALETTE_MODIFIER_COLOUR, 15, 0, 1, 16),
];

/// `_road_depot_SW`.
static ROAD_DEPOT_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line(0x582 | 1 << PALETTE_MODIFIER_COLOUR, 0, 0, 16, 1),
    tile_seq_line(0x583 | 1 << PALETTE_MODIFIER_COLOUR, 0, 15, 16, 1),
];

/// `_road_depot_NW`.
static ROAD_DEPOT_NW: [DrawTileSeqStruct; 1] = [tile_seq_line(
    0x585 | 1 << PALETTE_MODIFIER_COLOUR,
    15,
    0,
    1,
    16,
)];

/// `_road_depot`: a row for each `DiagDirection`.
pub(crate) static ROAD_DEPOT: [DrawTileSprites;
    DiagDirection::DIAGDIR_END.to_underlying() as usize] = [
    row(0xA4A, &ROAD_DEPOT_NE),
    row(0xA4A, &ROAD_DEPOT_SE),
    row(0xA4A, &ROAD_DEPOT_SW),
    row(0xA4A, &ROAD_DEPOT_NW),
];

/* Sprite layout for level crossings. The SpriteIDs are actually offsets
 * from the base SpriteID returned from the NewGRF sprite resolver. */

/// `_crossing_layout_ALL`.
static CROSSING_LAYOUT_ALL: [DrawTileSeqStruct; 4] = [
    tile_seq_line(2, 0, 0, 3, 3),
    tile_seq_line(4, 0, 13, 3, 3),
    tile_seq_line(6, 13, 0, 3, 3),
    tile_seq_line(8, 13, 13, 3, 3),
];

/// `_crossing_layout`.
pub(crate) static CROSSING_LAYOUT: DrawTileSprites = row(0, &CROSSING_LAYOUT_ALL);

/// `_crossing_layout_SW_ALL`.
static CROSSING_LAYOUT_SW_ALL: [DrawTileSeqStruct; 2] = [
    tile_seq_line(6, 13, 0, 3, 3),
    tile_seq_line(8, 13, 13, 3, 3),
];

/// `_crossing_layout_SW`.
pub(crate) static CROSSING_LAYOUT_SW: DrawTileSprites = row(0, &CROSSING_LAYOUT_SW_ALL);

/// `_crossing_layout_NW_ALL`.
static CROSSING_LAYOUT_NW_ALL: [DrawTileSeqStruct; 2] =
    [tile_seq_line(2, 0, 0, 3, 3), tile_seq_line(6, 13, 0, 3, 3)];

/// `_crossing_layout_NW`.
pub(crate) static CROSSING_LAYOUT_NW: DrawTileSprites = row(0, &CROSSING_LAYOUT_NW_ALL);

/// `_crossing_layout_NE_ALL`.
static CROSSING_LAYOUT_NE_ALL: [DrawTileSeqStruct; 2] =
    [tile_seq_line(2, 0, 0, 3, 3), tile_seq_line(4, 0, 13, 3, 3)];

/// `_crossing_layout_NE`.
pub(crate) static CROSSING_LAYOUT_NE: DrawTileSprites = row(0, &CROSSING_LAYOUT_NE_ALL);

/// `_crossing_layout_SE_ALL`.
static CROSSING_LAYOUT_SE_ALL: [DrawTileSeqStruct; 2] = [
    tile_seq_line(4, 0, 13, 3, 3),
    tile_seq_line(8, 13, 13, 3, 3),
];

/// `_crossing_layout_SE`.
pub(crate) static CROSSING_LAYOUT_SE: DrawTileSprites = row(0, &CROSSING_LAYOUT_SE_ALL);

/// `_road_backpole_sprites_1`: the poles behind a road, by its `RoadBits`.
pub(crate) static ROAD_BACKPOLE_SPRITES_1: [SpriteID; 16] = [
    0, 0x54, 0x55, 0x5B, 0x54, 0x54, 0x5E, 0x5A, 0x55, 0x5C, 0x55, 0x58, 0x5D, 0x57, 0x59, 0x56,
];

/// `_road_frontwire_sprites_1`: the wires over a road, by its `RoadBits`.
pub(crate) static ROAD_FRONTWIRE_SPRITES_1: [SpriteID; 16] = [
    0, 0x38, 0x39, 0x40, 0x38, 0x38, 0x43, 0x3E, 0x39, 0x41, 0x39, 0x3C, 0x42, 0x3B, 0x3D, 0x3A,
];

/// `DrawRoadTileStruct`: a lamp or a tree beside a road.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawRoadTileStruct {
    /// The sprite.
    pub(crate) image: u16,
    /// Its place on the tile in X direction.
    pub(crate) subcoord_x: u8,
    /// Its place on the tile in Y direction.
    pub(crate) subcoord_y: u8,
}

/// The macro `MAKELINE`.
const fn makeline(image: u16, subcoord_x: u8, subcoord_y: u8) -> DrawRoadTileStruct {
    DrawRoadTileStruct {
        image,
        subcoord_x,
        subcoord_y,
    }
}

/// `_roadside_nothing`.
static ROADSIDE_NOTHING: [DrawRoadTileStruct; 0] = [];

/// `_road_display_datas2_3`.
static ROAD_DISPLAY_DATAS2_3: [DrawRoadTileStruct; 1] = [makeline(0x57f, 1, 8)];

/// `_road_display_datas2_5`.
static ROAD_DISPLAY_DATAS2_5: [DrawRoadTileStruct; 2] =
    [makeline(0x57f, 1, 8), makeline(0x57e, 14, 8)];

/// `_road_display_datas2_6`.
static ROAD_DISPLAY_DATAS2_6: [DrawRoadTileStruct; 1] = [makeline(0x57e, 8, 1)];

/// `_road_display_datas2_7`.
static ROAD_DISPLAY_DATAS2_7: [DrawRoadTileStruct; 1] = [makeline(0x57f, 1, 8)];

/// `_road_display_datas2_9`.
static ROAD_DISPLAY_DATAS2_9: [DrawRoadTileStruct; 1] = [makeline(0x57f, 8, 14)];

/// `_road_display_datas2_10`.
static ROAD_DISPLAY_DATAS2_10: [DrawRoadTileStruct; 2] =
    [makeline(0x57f, 8, 14), makeline(0x57e, 8, 1)];

/// `_road_display_datas2_11`.
static ROAD_DISPLAY_DATAS2_11: [DrawRoadTileStruct; 1] = [makeline(0x57f, 8, 14)];

/// `_road_display_datas2_12`.
static ROAD_DISPLAY_DATAS2_12: [DrawRoadTileStruct; 1] = [makeline(0x57e, 8, 1)];

/// `_road_display_datas2_13`.
static ROAD_DISPLAY_DATAS2_13: [DrawRoadTileStruct; 1] = [makeline(0x57e, 14, 8)];

/// `_road_display_datas2_14`.
static ROAD_DISPLAY_DATAS2_14: [DrawRoadTileStruct; 1] = [makeline(0x57e, 8, 1)];

/// `_road_display_datas2_19`.
static ROAD_DISPLAY_DATAS2_19: [DrawRoadTileStruct; 3] = [
    makeline(0x1212, 0, 2),
    makeline(0x1212, 3, 9),
    makeline(0x1212, 10, 12),
];

/// `_road_display_datas2_21`.
static ROAD_DISPLAY_DATAS2_21: [DrawRoadTileStruct; 4] = [
    makeline(0x1212, 0, 2),
    makeline(0x1212, 0, 10),
    makeline(0x1212, 12, 2),
    makeline(0x1212, 12, 10),
];

/// `_road_display_datas2_22`.
static ROAD_DISPLAY_DATAS2_22: [DrawRoadTileStruct; 3] = [
    makeline(0x1212, 10, 0),
    makeline(0x1212, 3, 3),
    makeline(0x1212, 0, 10),
];

/// `_road_display_datas2_23`.
static ROAD_DISPLAY_DATAS2_23: [DrawRoadTileStruct; 2] =
    [makeline(0x1212, 0, 2), makeline(0x1212, 0, 10)];

/// `_road_display_datas2_25`.
static ROAD_DISPLAY_DATAS2_25: [DrawRoadTileStruct; 3] = [
    makeline(0x1212, 12, 2),
    makeline(0x1212, 9, 9),
    makeline(0x1212, 2, 12),
];

/// `_road_display_datas2_26`.
static ROAD_DISPLAY_DATAS2_26: [DrawRoadTileStruct; 4] = [
    makeline(0x1212, 2, 0),
    makeline(0x1212, 10, 0),
    makeline(0x1212, 2, 12),
    makeline(0x1212, 10, 12),
];

/// `_road_display_datas2_27`.
static ROAD_DISPLAY_DATAS2_27: [DrawRoadTileStruct; 2] =
    [makeline(0x1212, 2, 12), makeline(0x1212, 10, 12)];

/// `_road_display_datas2_28`.
static ROAD_DISPLAY_DATAS2_28: [DrawRoadTileStruct; 3] = [
    makeline(0x1212, 2, 0),
    makeline(0x1212, 9, 3),
    makeline(0x1212, 12, 10),
];

/// `_road_display_datas2_29`.
static ROAD_DISPLAY_DATAS2_29: [DrawRoadTileStruct; 2] =
    [makeline(0x1212, 12, 2), makeline(0x1212, 12, 10)];

/// `_road_display_datas2_30`.
static ROAD_DISPLAY_DATAS2_30: [DrawRoadTileStruct; 2] =
    [makeline(0x1212, 2, 0), makeline(0x1212, 10, 0)];

/// The details of a roadside, by the `RoadBits` of the road and the tram track.
type RoadsideDetails = [&'static [DrawRoadTileStruct]; 16];

/// `_roadside_none`.
static ROADSIDE_NONE: RoadsideDetails = [&ROADSIDE_NOTHING; 16];

/// `_roadside_lamps`.
static ROADSIDE_LAMPS: RoadsideDetails = [
    &ROADSIDE_NOTHING,
    &ROADSIDE_NOTHING,
    &ROADSIDE_NOTHING,
    &ROAD_DISPLAY_DATAS2_3,
    &ROADSIDE_NOTHING,
    &ROAD_DISPLAY_DATAS2_5,
    &ROAD_DISPLAY_DATAS2_6,
    &ROAD_DISPLAY_DATAS2_7,
    &ROADSIDE_NOTHING,
    &ROAD_DISPLAY_DATAS2_9,
    &ROAD_DISPLAY_DATAS2_10,
    &ROAD_DISPLAY_DATAS2_11,
    &ROAD_DISPLAY_DATAS2_12,
    &ROAD_DISPLAY_DATAS2_13,
    &ROAD_DISPLAY_DATAS2_14,
    &ROADSIDE_NOTHING,
];

/// `_roadside_trees`.
static ROADSIDE_TREES: RoadsideDetails = [
    &ROADSIDE_NOTHING,
    &ROADSIDE_NOTHING,
    &ROADSIDE_NOTHING,
    &ROAD_DISPLAY_DATAS2_19,
    &ROADSIDE_NOTHING,
    &ROAD_DISPLAY_DATAS2_21,
    &ROAD_DISPLAY_DATAS2_22,
    &ROAD_DISPLAY_DATAS2_23,
    &ROADSIDE_NOTHING,
    &ROAD_DISPLAY_DATAS2_25,
    &ROAD_DISPLAY_DATAS2_26,
    &ROAD_DISPLAY_DATAS2_27,
    &ROAD_DISPLAY_DATAS2_28,
    &ROAD_DISPLAY_DATAS2_29,
    &ROAD_DISPLAY_DATAS2_30,
    &ROADSIDE_NOTHING,
];

/// `_road_display_table`: a row for each `Roadside` without road works.
pub(crate) static ROAD_DISPLAY_TABLE: [&RoadsideDetails; 6] = [
    &ROADSIDE_NONE,
    &ROADSIDE_NONE,
    &ROADSIDE_NONE,
    &ROADSIDE_LAMPS,
    &ROADSIDE_NONE,
    &ROADSIDE_TREES,
];
