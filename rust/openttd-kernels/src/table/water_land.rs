/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/water_land.h`: sprites to use and how to display them for water tiles (depots/locks).

use crate::direction_type::{Axis, DiagDirection};
use crate::gfx_type::{PalSpriteID, SpriteID};
use crate::sprite::{Coord3D, DrawTileSeqStruct, DrawTileSprites, TILE_SIZE_EXTENT};
use crate::sprites::{PAL_NONE, PALETTE_MODIFIER_COLOUR};
use crate::water_map::{DepotPart, LockPart};

/// The macro `TILE_SEQ_LINE`: an image without a palette in a sequence, from its offset, its size
/// and the sprite to draw.
const fn tile_seq_line(origin: [i8; 3], extent: [u8; 3], img: SpriteID) -> DrawTileSeqStruct {
    let ([x, y, z], [sx, sy, sz]) = (origin, extent);
    DrawTileSeqStruct {
        origin: Coord3D { x, y, z },
        extent: Coord3D {
            x: sx,
            y: sy,
            z: sz,
        },
        offset: Coord3D { x: 0, y: 0, z: 0 },
        image: PalSpriteID {
            sprite: img,
            pal: PAL_NONE,
        },
    }
}

/// The macro `TILE_SPRITE_LINE`: the ground sprite without palette of the tile, and the sequence
/// of its child sprites.
const fn tile_sprite_line(img: SpriteID, seq: &'static [DrawTileSeqStruct]) -> DrawTileSprites {
    DrawTileSprites {
        ground: PalSpriteID {
            sprite: img,
            pal: PAL_NONE,
        },
        seq,
    }
}

/// `_shipdepot_display_ne_seq`.
static SHIPDEPOT_DISPLAY_NE_SEQ: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 15, 0],
    [16, 1, 0x14],
    0xFE8 | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_shipdepot_display_sw_seq`.
static SHIPDEPOT_DISPLAY_SW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 1, 0x14], 0xFEA),
    tile_seq_line(
        [0, 15, 0],
        [16, 1, 0x14],
        0xFE6 | 1 << PALETTE_MODIFIER_COLOUR,
    ),
];

/// `_shipdepot_display_nw_seq`.
static SHIPDEPOT_DISPLAY_NW_SEQ: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [15, 0, 0],
    [1, 0x10, 0x14],
    0xFE9 | 1 << PALETTE_MODIFIER_COLOUR,
)];

/// `_shipdepot_display_se_seq`.
static SHIPDEPOT_DISPLAY_SE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, 16, 0x14], 0xFEB),
    tile_seq_line(
        [15, 0, 0],
        [1, 16, 0x14],
        0xFE7 | 1 << PALETTE_MODIFIER_COLOUR,
    ),
];

/// `_shipdepot_display_data`: the parts of a ship depot along each axis.
pub(crate) static SHIPDEPOT_DISPLAY_DATA: [[DrawTileSprites;
    DepotPart::End.to_underlying() as usize];
    Axis::AXIS_END.to_underlying() as usize] = [
    [
        // AXIS_X
        tile_sprite_line(0xFDD, &SHIPDEPOT_DISPLAY_NE_SEQ), // DepotPart::North
        tile_sprite_line(0xFDD, &SHIPDEPOT_DISPLAY_SW_SEQ), // DepotPart::South
    ],
    [
        // AXIS_Y
        tile_sprite_line(0xFDD, &SHIPDEPOT_DISPLAY_NW_SEQ), // DepotPart::North
        tile_sprite_line(0xFDD, &SHIPDEPOT_DISPLAY_SE_SEQ), // DepotPart::South
    ],
];

/// Sub-tile height of rear wall of lower part.
const LOCK_HEIGHT_LOWER_REAR: u8 = 6;
/// Sub-tile height of front wall of lower part.
const LOCK_HEIGHT_LOWER_FRONT: u8 = 10;
/// Sub-tile height of rear wall of middle part.
const LOCK_HEIGHT_MIDDLE_REAR: u8 = 6;
/// Sub-tile height of front wall of middle part.
const LOCK_HEIGHT_MIDDLE_FRONT: u8 = 10;
/// Sub-tile height of rear wall of upper part.
const LOCK_HEIGHT_UPPER_REAR: u8 = 6;
/// Sub-tile height of front wall of upper part.
const LOCK_HEIGHT_UPPER_FRONT: u8 = 6;

/// `_lock_display_middle_ne_seq`.
static LOCK_DISPLAY_MIDDLE_NE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_MIDDLE_REAR], 1),
    tile_seq_line(
        [0, 15, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_MIDDLE_FRONT],
        4 + 1,
    ),
];

/// `_lock_display_middle_se_seq`.
static LOCK_DISPLAY_MIDDLE_SE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_MIDDLE_REAR], 0),
    tile_seq_line(
        [15, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_MIDDLE_FRONT],
        4,
    ),
];

/// `_lock_display_middle_sw_seq`.
static LOCK_DISPLAY_MIDDLE_SW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_MIDDLE_REAR], 2),
    tile_seq_line(
        [0, 15, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_MIDDLE_FRONT],
        4 + 2,
    ),
];

/// `_lock_display_middle_nw_seq`.
static LOCK_DISPLAY_MIDDLE_NW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_MIDDLE_REAR], 3),
    tile_seq_line(
        [15, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_MIDDLE_FRONT],
        4 + 3,
    ),
];

/// `_lock_display_lower_ne_seq`.
static LOCK_DISPLAY_LOWER_NE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_LOWER_REAR],
        8 + 1,
    ),
    tile_seq_line(
        [0, 15, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_LOWER_FRONT],
        12 + 1,
    ),
];

/// `_lock_display_lower_se_seq`.
static LOCK_DISPLAY_LOWER_SE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_LOWER_REAR], 8),
    tile_seq_line(
        [15, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_LOWER_FRONT],
        12,
    ),
];

/// `_lock_display_lower_sw_seq`.
static LOCK_DISPLAY_LOWER_SW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_LOWER_REAR],
        8 + 2,
    ),
    tile_seq_line(
        [0, 15, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_LOWER_FRONT],
        12 + 2,
    ),
];

/// `_lock_display_lower_nw_seq`.
static LOCK_DISPLAY_LOWER_NW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_LOWER_REAR],
        8 + 3,
    ),
    tile_seq_line(
        [15, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_LOWER_FRONT],
        12 + 3,
    ),
];

/// `_lock_display_upper_ne_seq`.
static LOCK_DISPLAY_UPPER_NE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_UPPER_REAR],
        16 + 1,
    ),
    tile_seq_line(
        [0, 15, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_UPPER_FRONT],
        20 + 1,
    ),
];

/// `_lock_display_upper_se_seq`.
static LOCK_DISPLAY_UPPER_SE_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_UPPER_REAR], 16),
    tile_seq_line(
        [15, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_UPPER_FRONT],
        20,
    ),
];

/// `_lock_display_upper_sw_seq`.
static LOCK_DISPLAY_UPPER_SW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_UPPER_REAR],
        16 + 2,
    ),
    tile_seq_line(
        [0, 15, 0],
        [TILE_SIZE_EXTENT, 1, LOCK_HEIGHT_UPPER_FRONT],
        20 + 2,
    ),
];

/// `_lock_display_upper_nw_seq`.
static LOCK_DISPLAY_UPPER_NW_SEQ: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_UPPER_REAR],
        16 + 3,
    ),
    tile_seq_line(
        [15, 0, 0],
        [1, TILE_SIZE_EXTENT, LOCK_HEIGHT_UPPER_FRONT],
        20 + 3,
    ),
];

/// `_lock_display_data`: the parts of a lock in each direction.
pub(crate) static LOCK_DISPLAY_DATA: [[DrawTileSprites;
    DiagDirection::DIAGDIR_END.to_underlying() as usize];
    LockPart::End.to_underlying() as usize] = [
    [
        // LockPart::Middle
        tile_sprite_line(1, &LOCK_DISPLAY_MIDDLE_NE_SEQ), // NE
        tile_sprite_line(0, &LOCK_DISPLAY_MIDDLE_SE_SEQ), // SE
        tile_sprite_line(2, &LOCK_DISPLAY_MIDDLE_SW_SEQ), // SW
        tile_sprite_line(3, &LOCK_DISPLAY_MIDDLE_NW_SEQ), // NW
    ],
    [
        // LockPart::Lower
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_LOWER_NE_SEQ), // NE
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_LOWER_SE_SEQ), // SE
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_LOWER_SW_SEQ), // SW
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_LOWER_NW_SEQ), // NW
    ],
    [
        // LockPart::Upper
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_UPPER_NE_SEQ), // NE
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_UPPER_SE_SEQ), // SE
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_UPPER_SW_SEQ), // SW
        tile_sprite_line(0xFDD, &LOCK_DISPLAY_UPPER_NW_SEQ), // NW
    ],
];
