/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/bridge_land.h`: all the sprites for bridges, and the specifications of the original
//! bridges.
//!
//! It consists of a number of arrays. `BRIDGE_SPRITE_TABLE_n_m` defines all the sprites of a bridge
//! besides the pylons: `n` is the type of the bridge and `m` the section, the last of which are the
//! heads.
//!
//! Sprites for middle sections are arranged in groups of four, the elements are:
//! 1. Element containing the track. This element is logically behind the vehicle.
//! 2. Element containing the structure that is logically between the vehicle and the camera
//! 3. Element containing the pylons.
//!
//! First group is for railway in X direction, second for railway in Y direction, two groups each
//! follow for road, monorail and maglev
//!
//! Elements for heads are arranged in groups of eight:
//! 1. X direction, north end, flat
//! 2. Y direction, north end, flat
//! 3. X direction, south end, flat
//! 4. Y direction, south end, flat
//! 5. X direction, north end, sloped
//! 6. Y direction, north end, sloped
//! 7. X direction, south end, sloped
//! 8. Y direction, south end, sloped
//!
//! This is repeated 4 times, for rail, road, monorail, maglev

use crate::bridge::{
    BridgeMiddlePillarFlags, BridgeSpec, ControlFlags, MAX_BRIDGES, MIDDLE_PIECES,
    SPRITES_PER_BRIDGE_PIECE,
};
use crate::bridge_type::{BridgePieces, BridgePillarFlag, BridgePillarFlags};
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::industrytype::NativeVec;
use crate::sprites::{
    PAL_NONE, PALETTE_TO_STRUCT_BROWN, PALETTE_TO_STRUCT_CONCRETE, PALETTE_TO_STRUCT_RED,
    PALETTE_TO_STRUCT_WHITE, PALETTE_TO_STRUCT_YELLOW, SPR_AQUEDUCT_MIDDLE_X,
    SPR_AQUEDUCT_MIDDLE_Y, SPR_AQUEDUCT_PILLAR_X, SPR_AQUEDUCT_PILLAR_Y, SPR_AQUEDUCT_RAMP_NE,
    SPR_AQUEDUCT_RAMP_NW, SPR_AQUEDUCT_RAMP_SE, SPR_AQUEDUCT_RAMP_SW, SPR_BTCON_MGLV_X,
    SPR_BTCON_MGLV_Y, SPR_BTCON_MONO_X, SPR_BTCON_MONO_Y, SPR_BTCON_RAIL_X, SPR_BTCON_RAIL_Y,
    SPR_BTCON_ROAD_X, SPR_BTCON_ROAD_Y, SPR_BTCON_X_FRONT, SPR_BTCON_X_PILLAR, SPR_BTCON_Y_FRONT,
    SPR_BTCON_Y_PILLAR, SPR_BTGEN_MGLV_RAMP_X_DOWN, SPR_BTGEN_MGLV_RAMP_X_UP,
    SPR_BTGEN_MGLV_RAMP_Y_DOWN, SPR_BTGEN_MGLV_RAMP_Y_UP, SPR_BTGEN_MGLV_X_SLOPE_DOWN,
    SPR_BTGEN_MGLV_X_SLOPE_UP, SPR_BTGEN_MGLV_Y_SLOPE_DOWN, SPR_BTGEN_MGLV_Y_SLOPE_UP,
    SPR_BTGEN_MONO_RAMP_X_DOWN, SPR_BTGEN_MONO_RAMP_X_UP, SPR_BTGEN_MONO_RAMP_Y_DOWN,
    SPR_BTGEN_MONO_RAMP_Y_UP, SPR_BTGEN_MONO_X_SLOPE_DOWN, SPR_BTGEN_MONO_X_SLOPE_UP,
    SPR_BTGEN_MONO_Y_SLOPE_DOWN, SPR_BTGEN_MONO_Y_SLOPE_UP, SPR_BTGEN_RAIL_RAMP_X_DOWN,
    SPR_BTGEN_RAIL_RAMP_X_UP, SPR_BTGEN_RAIL_RAMP_Y_DOWN, SPR_BTGEN_RAIL_RAMP_Y_UP,
    SPR_BTGEN_RAIL_X_SLOPE_DOWN, SPR_BTGEN_RAIL_X_SLOPE_UP, SPR_BTGEN_RAIL_Y_SLOPE_DOWN,
    SPR_BTGEN_RAIL_Y_SLOPE_UP, SPR_BTGEN_ROAD_RAMP_X_DOWN, SPR_BTGEN_ROAD_RAMP_X_UP,
    SPR_BTGEN_ROAD_RAMP_Y_DOWN, SPR_BTGEN_ROAD_RAMP_Y_UP, SPR_BTGEN_ROAD_X_SLOPE_DOWN,
    SPR_BTGEN_ROAD_X_SLOPE_UP, SPR_BTGEN_ROAD_Y_SLOPE_DOWN, SPR_BTGEN_ROAD_Y_SLOPE_UP,
    SPR_BTSGA_MGLV_X_REAR, SPR_BTSGA_MGLV_Y_REAR, SPR_BTSGA_MONO_X_REAR, SPR_BTSGA_MONO_Y_REAR,
    SPR_BTSGA_RAIL_X_REAR, SPR_BTSGA_RAIL_Y_REAR, SPR_BTSGA_ROAD_X_REAR, SPR_BTSGA_ROAD_Y_REAR,
    SPR_BTSGA_X_FRONT, SPR_BTSGA_X_PILLAR, SPR_BTSGA_Y_FRONT, SPR_BTSGA_Y_PILLAR,
    SPR_BTSUS_MGLV_X_REAR_TILE_A, SPR_BTSUS_MGLV_X_REAR_TILE_B, SPR_BTSUS_MGLV_X_REAR_TILE_C,
    SPR_BTSUS_MGLV_X_REAR_TILE_D, SPR_BTSUS_MGLV_X_REAR_TILE_E, SPR_BTSUS_MGLV_X_REAR_TILE_F,
    SPR_BTSUS_MGLV_Y_REAR_TILE_A, SPR_BTSUS_MGLV_Y_REAR_TILE_B, SPR_BTSUS_MGLV_Y_REAR_TILE_C,
    SPR_BTSUS_MGLV_Y_REAR_TILE_D, SPR_BTSUS_MGLV_Y_REAR_TILE_E, SPR_BTSUS_MGLV_Y_REAR_TILE_F,
    SPR_BTSUS_MONO_X_REAR_TILE_A, SPR_BTSUS_MONO_X_REAR_TILE_B, SPR_BTSUS_MONO_X_REAR_TILE_C,
    SPR_BTSUS_MONO_X_REAR_TILE_D, SPR_BTSUS_MONO_X_REAR_TILE_E, SPR_BTSUS_MONO_X_REAR_TILE_F,
    SPR_BTSUS_MONO_Y_REAR_TILE_A, SPR_BTSUS_MONO_Y_REAR_TILE_B, SPR_BTSUS_MONO_Y_REAR_TILE_C,
    SPR_BTSUS_MONO_Y_REAR_TILE_D, SPR_BTSUS_MONO_Y_REAR_TILE_E, SPR_BTSUS_MONO_Y_REAR_TILE_F,
    SPR_BTSUS_RAIL_X_REAR_TILE_A, SPR_BTSUS_RAIL_X_REAR_TILE_B, SPR_BTSUS_RAIL_X_REAR_TILE_C,
    SPR_BTSUS_RAIL_X_REAR_TILE_D, SPR_BTSUS_RAIL_X_REAR_TILE_E, SPR_BTSUS_RAIL_X_REAR_TILE_F,
    SPR_BTSUS_RAIL_Y_REAR_TILE_A, SPR_BTSUS_RAIL_Y_REAR_TILE_B, SPR_BTSUS_RAIL_Y_REAR_TILE_C,
    SPR_BTSUS_RAIL_Y_REAR_TILE_D, SPR_BTSUS_RAIL_Y_REAR_TILE_E, SPR_BTSUS_RAIL_Y_REAR_TILE_F,
    SPR_BTSUS_ROAD_X_REAR_TILE_A, SPR_BTSUS_ROAD_X_REAR_TILE_B, SPR_BTSUS_ROAD_X_REAR_TILE_C,
    SPR_BTSUS_ROAD_X_REAR_TILE_D, SPR_BTSUS_ROAD_X_REAR_TILE_E, SPR_BTSUS_ROAD_X_REAR_TILE_F,
    SPR_BTSUS_ROAD_Y_REAR_TILE_A, SPR_BTSUS_ROAD_Y_REAR_TILE_B, SPR_BTSUS_ROAD_Y_REAR_TILE_C,
    SPR_BTSUS_ROAD_Y_REAR_TILE_D, SPR_BTSUS_ROAD_Y_REAR_TILE_E, SPR_BTSUS_ROAD_Y_REAR_TILE_F,
    SPR_BTSUS_X_FRONT, SPR_BTSUS_X_FRONT_TILE_A, SPR_BTSUS_X_FRONT_TILE_B,
    SPR_BTSUS_X_FRONT_TILE_C, SPR_BTSUS_X_FRONT_TILE_D, SPR_BTSUS_X_FRONT_TILE_E,
    SPR_BTSUS_X_PILLAR_TILE_A, SPR_BTSUS_X_PILLAR_TILE_B, SPR_BTSUS_X_PILLAR_TILE_C,
    SPR_BTSUS_X_PILLAR_TILE_D, SPR_BTSUS_X_PILLAR_TILE_E, SPR_BTSUS_Y_FRONT,
    SPR_BTSUS_Y_FRONT_TILE_A, SPR_BTSUS_Y_FRONT_TILE_B, SPR_BTSUS_Y_FRONT_TILE_C,
    SPR_BTSUS_Y_FRONT_TILE_D, SPR_BTSUS_Y_FRONT_TILE_E, SPR_BTSUS_Y_PILLAR_TILE_A,
    SPR_BTSUS_Y_PILLAR_TILE_B, SPR_BTSUS_Y_PILLAR_TILE_C, SPR_BTSUS_Y_PILLAR_TILE_D,
    SPR_BTSUS_Y_PILLAR_TILE_E, SPR_BTWDN_MGLV_RAMP_X_DOWN, SPR_BTWDN_MGLV_RAMP_X_UP,
    SPR_BTWDN_MGLV_RAMP_Y_DOWN, SPR_BTWDN_MGLV_RAMP_Y_UP, SPR_BTWDN_MGLV_X_REAR,
    SPR_BTWDN_MGLV_X_SLOPE_DOWN, SPR_BTWDN_MGLV_X_SLOPE_UP, SPR_BTWDN_MGLV_Y_REAR,
    SPR_BTWDN_MGLV_Y_SLOPE_DOWN, SPR_BTWDN_MGLV_Y_SLOPE_UP, SPR_BTWDN_MONO_RAMP_X_DOWN,
    SPR_BTWDN_MONO_RAMP_X_UP, SPR_BTWDN_MONO_RAMP_Y_DOWN, SPR_BTWDN_MONO_RAMP_Y_UP,
    SPR_BTWDN_MONO_X_REAR, SPR_BTWDN_MONO_X_SLOPE_DOWN, SPR_BTWDN_MONO_X_SLOPE_UP,
    SPR_BTWDN_MONO_Y_REAR, SPR_BTWDN_MONO_Y_SLOPE_DOWN, SPR_BTWDN_MONO_Y_SLOPE_UP,
    SPR_BTWDN_RAIL_RAMP_X_DOWN, SPR_BTWDN_RAIL_RAMP_X_UP, SPR_BTWDN_RAIL_RAMP_Y_DOWN,
    SPR_BTWDN_RAIL_RAMP_Y_UP, SPR_BTWDN_RAIL_X_REAR, SPR_BTWDN_RAIL_X_SLOPE_DOWN,
    SPR_BTWDN_RAIL_X_SLOPE_UP, SPR_BTWDN_RAIL_Y_REAR, SPR_BTWDN_RAIL_Y_SLOPE_DOWN,
    SPR_BTWDN_RAIL_Y_SLOPE_UP, SPR_BTWDN_ROAD_RAMP_X_DOWN, SPR_BTWDN_ROAD_RAMP_X_UP,
    SPR_BTWDN_ROAD_RAMP_Y_DOWN, SPR_BTWDN_ROAD_RAMP_Y_UP, SPR_BTWDN_ROAD_X_REAR,
    SPR_BTWDN_ROAD_X_SLOPE_DOWN, SPR_BTWDN_ROAD_X_SLOPE_UP, SPR_BTWDN_ROAD_Y_REAR,
    SPR_BTWDN_ROAD_Y_SLOPE_DOWN, SPR_BTWDN_ROAD_Y_SLOPE_UP, SPR_BTWDN_X_FRONT, SPR_BTWDN_X_PILLAR,
    SPR_BTWDN_Y_FRONT, SPR_BTWDN_Y_PILLAR,
};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_BRIDGE_NAME_CANTILEVER_STEEL, STR_BRIDGE_NAME_CONCRETE, STR_BRIDGE_NAME_GIRDER_STEEL,
    STR_BRIDGE_NAME_SUSPENSION_CONCRETE, STR_BRIDGE_NAME_SUSPENSION_STEEL,
    STR_BRIDGE_NAME_TUBULAR_STEEL, STR_BRIDGE_NAME_WOODEN, STR_BRIDGE_TUBULAR_SILICON,
    STR_LAI_BRIDGE_DESCRIPTION_RAIL_CANTILEVER_STEEL, STR_LAI_BRIDGE_DESCRIPTION_RAIL_CONCRETE,
    STR_LAI_BRIDGE_DESCRIPTION_RAIL_GIRDER_STEEL,
    STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_CONCRETE,
    STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_STEEL,
    STR_LAI_BRIDGE_DESCRIPTION_RAIL_TUBULAR_STEEL, STR_LAI_BRIDGE_DESCRIPTION_RAIL_WOODEN,
    STR_LAI_BRIDGE_DESCRIPTION_ROAD_CANTILEVER_STEEL, STR_LAI_BRIDGE_DESCRIPTION_ROAD_CONCRETE,
    STR_LAI_BRIDGE_DESCRIPTION_ROAD_GIRDER_STEEL,
    STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_CONCRETE,
    STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_STEEL,
    STR_LAI_BRIDGE_DESCRIPTION_ROAD_TUBULAR_STEEL, STR_LAI_BRIDGE_DESCRIPTION_ROAD_WOODEN,
};
use crate::timer_game_calendar::CalendarYear;

/// The macro `MN`: a sprite without a palette.
const fn mn(sprite: SpriteID) -> PalSpriteID {
    PalSpriteID::new(sprite, PAL_NONE)
}

/// The macro `MR`: a red sprite.
const fn mr(sprite: SpriteID) -> PalSpriteID {
    PalSpriteID::new(sprite, PALETTE_TO_STRUCT_RED)
}

/// The macro `MW`: a white sprite.
const fn mw(sprite: SpriteID) -> PalSpriteID {
    PalSpriteID::new(sprite, PALETTE_TO_STRUCT_WHITE)
}

/// The macro `MC`: a sprite in the colour of concrete.
const fn mc(sprite: SpriteID) -> PalSpriteID {
    PalSpriteID::new(sprite, PALETTE_TO_STRUCT_CONCRETE)
}

/// A yellow sprite, for which the original has no macro.
const fn my(sprite: SpriteID) -> PalSpriteID {
    PalSpriteID::new(sprite, PALETTE_TO_STRUCT_YELLOW)
}

/// A brown sprite, for which the original has no macro.
const fn mb(sprite: SpriteID) -> PalSpriteID {
    PalSpriteID::new(sprite, PALETTE_TO_STRUCT_BROWN)
}

/// The sprites of a piece of a bridge: four for each axis of each transport, or a head for each
/// of its places and slopes, as the module describes.
type BridgeSpriteTable = [[PalSpriteID; 4]; SPRITES_PER_BRIDGE_PIECE as usize / 4];

/// The table of each of the [`BridgePieces`].
type BridgeSpritePieces =
    [&'static BridgeSpriteTable; BridgePieces::NUM_BRIDGE_PIECES.to_underlying() as usize];

/// Sprite table for middle part of aqueduct (`_aqueduct_sprite_table_middle`).
pub(crate) static AQUEDUCT_SPRITE_TABLE_MIDDLE: [[PalSpriteID; 4]; 2] = [
    [
        mn(SPR_AQUEDUCT_MIDDLE_X),
        mn(0),
        mn(SPR_AQUEDUCT_PILLAR_X),
        mn(0),
    ], // AXIS_X
    [
        mn(SPR_AQUEDUCT_MIDDLE_Y),
        mn(0),
        mn(SPR_AQUEDUCT_PILLAR_Y),
        mn(0),
    ], // AXIS_Y
];

/// Sprite table for head part of aqueduct (`_aqueduct_sprite_table_heads`).
pub(crate) static AQUEDUCT_SPRITE_TABLE_HEADS: [[PalSpriteID; 4]; 1] = [[
    mn(SPR_AQUEDUCT_RAMP_SW),
    mn(SPR_AQUEDUCT_RAMP_SE),
    mn(SPR_AQUEDUCT_RAMP_NE),
    mn(SPR_AQUEDUCT_RAMP_NW),
]];

/// `_bridge_sprite_table_suspension_oxide_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_NORTH: BridgeSpriteTable = [
    [mn(0x9A9), mn(0x99F), mn(0x9B1), mn(0)],
    [mn(0x9A5), mn(0x997), mn(0x9AD), mn(0)],
    [mn(0x99D), mn(0x99F), mn(0x9B1), mn(0)],
    [mn(0x995), mn(0x997), mn(0x9AD), mn(0)],
    [mn(0x10F2), mn(0x99F), mn(0x9B1), mn(0)],
    [mn(0x10EE), mn(0x997), mn(0x9AD), mn(0)],
    [mn(0x111A), mn(0x99F), mn(0x9B1), mn(0)],
    [mn(0x1116), mn(0x997), mn(0x9AD), mn(0)],
];

/// `_bridge_sprite_table_suspension_oxide_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_SOUTH: BridgeSpriteTable = [
    [mn(0x9AA), mn(0x9A0), mn(0x9B2), mn(0)],
    [mn(0x9A6), mn(0x998), mn(0x9AE), mn(0)],
    [mn(0x99E), mn(0x9A0), mn(0x9B2), mn(0)],
    [mn(0x996), mn(0x998), mn(0x9AE), mn(0)],
    [mn(0x10F3), mn(0x9A0), mn(0x9B2), mn(0)],
    [mn(0x10EF), mn(0x998), mn(0x9AE), mn(0)],
    [mn(0x111B), mn(0x9A0), mn(0x9B2), mn(0)],
    [mn(0x1117), mn(0x998), mn(0x9AE), mn(0)],
];

/// `_bridge_sprite_table_suspension_oxide_inner_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_INNER_NORTH: BridgeSpriteTable = [
    [mn(0x9AC), mn(0x9A4), mn(0x9B4), mn(0)],
    [mn(0x9A8), mn(0x99C), mn(0x9B0), mn(0)],
    [mn(0x9A2), mn(0x9A4), mn(0x9B4), mn(0)],
    [mn(0x99A), mn(0x99C), mn(0x9B0), mn(0)],
    [mn(0x10F5), mn(0x9A4), mn(0x9B4), mn(0)],
    [mn(0x10F1), mn(0x99C), mn(0x9B0), mn(0)],
    [mn(0x111D), mn(0x9A4), mn(0x9B4), mn(0)],
    [mn(0x1119), mn(0x99C), mn(0x9B0), mn(0)],
];

/// `_bridge_sprite_table_suspension_oxide_inner_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_INNER_SOUTH: BridgeSpriteTable = [
    [mn(0x9AB), mn(0x9A3), mn(0x9B3), mn(0)],
    [mn(0x9A7), mn(0x99B), mn(0x9AF), mn(0)],
    [mn(0x9A1), mn(0x9A3), mn(0x9B3), mn(0)],
    [mn(0x999), mn(0x99B), mn(0x9AF), mn(0)],
    [mn(0x10F4), mn(0x9A3), mn(0x9B3), mn(0)],
    [mn(0x10F0), mn(0x99B), mn(0x9AF), mn(0)],
    [mn(0x111C), mn(0x9A3), mn(0x9B3), mn(0)],
    [mn(0x1118), mn(0x99B), mn(0x9AF), mn(0)],
];

/// `_bridge_sprite_table_suspension_oxide_middle_odd`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_MIDDLE_ODD: BridgeSpriteTable = [
    [mn(0x9B6), mn(0x9BA), mn(0x9BC), mn(0)],
    [mn(0x9B5), mn(0x9B9), mn(0x9BB), mn(0)],
    [mn(0x9B8), mn(0x9BA), mn(0x9BC), mn(0)],
    [mn(0x9B7), mn(0x9B9), mn(0x9BB), mn(0)],
    [mn(0x10F7), mn(0x9BA), mn(0x9BC), mn(0)],
    [mn(0x10F6), mn(0x9B9), mn(0x9BB), mn(0)],
    [mn(0x111F), mn(0x9BA), mn(0x9BC), mn(0)],
    [mn(0x111E), mn(0x9B9), mn(0x9BB), mn(0)],
];

/// `_bridge_sprite_table_suspension_middle_even`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_MIDDLE_EVEN: BridgeSpriteTable = [
    [mn(0x9BD), mn(0x9C1), mn(0), mn(0)],
    [mn(0x9BE), mn(0x9C2), mn(0), mn(0)],
    [mn(0x9BF), mn(0x9C1), mn(0), mn(0)],
    [mn(0x9C0), mn(0x9C2), mn(0), mn(0)],
    [mn(0x10F8), mn(0x9C1), mn(0), mn(0)],
    [mn(0x10F9), mn(0x9C2), mn(0), mn(0)],
    [mn(0x1120), mn(0x9C1), mn(0), mn(0)],
    [mn(0x1121), mn(0x9C2), mn(0), mn(0)],
];

/// `_bridge_sprite_table_generic_oxide_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_GENERIC_OXIDE_HEADS: BridgeSpriteTable = [
    [mn(0x986), mn(0x988), mn(0x985), mn(0x987)],
    [mn(0x98A), mn(0x98C), mn(0x989), mn(0x98B)],
    [mn(0x98E), mn(0x990), mn(0x98D), mn(0x98F)],
    [mn(0x992), mn(0x994), mn(0x991), mn(0x993)],
    [mn(0x10E7), mn(0x10E9), mn(0x10E6), mn(0x10E8)],
    [mn(0x10EB), mn(0x10ED), mn(0x10EA), mn(0x10EC)],
    [mn(0x110F), mn(0x1111), mn(0x110E), mn(0x1110)],
    [mn(0x1113), mn(0x1115), mn(0x1112), mn(0x1114)],
];

/// `_bridge_sprite_table_suspension_yellow_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_NORTH: BridgeSpriteTable = [
    [my(0x9A9), my(0x99F), my(0x9B1), mn(0)],
    [my(0x9A5), my(0x997), my(0x9AD), mn(0)],
    [my(0x99D), my(0x99F), my(0x9B1), mn(0)],
    [my(0x995), my(0x997), my(0x9AD), mn(0)],
    [my(0x10F2), my(0x99F), my(0x9B1), mn(0)],
    [my(0x10EE), my(0x997), my(0x9AD), mn(0)],
    [my(0x111A), my(0x99F), my(0x9B1), mn(0)],
    [my(0x1116), my(0x997), my(0x9AD), mn(0)],
];

/// `_bridge_sprite_table_suspension_yellow_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_SOUTH: BridgeSpriteTable = [
    [my(0x9AA), my(0x9A0), my(0x9B2), mn(0)],
    [my(0x9A6), my(0x998), my(0x9AE), mn(0)],
    [my(0x99E), my(0x9A0), my(0x9B2), mn(0)],
    [my(0x996), my(0x998), my(0x9AE), mn(0)],
    [my(0x10F3), my(0x9A0), my(0x9B2), mn(0)],
    [my(0x10EF), my(0x998), my(0x9AE), mn(0)],
    [my(0x111B), my(0x9A0), my(0x9B2), mn(0)],
    [my(0x1117), my(0x998), my(0x9AE), mn(0)],
];

/// `_bridge_sprite_table_suspension_yellow_inner_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_INNER_NORTH: BridgeSpriteTable = [
    [my(0x9AC), my(0x9A4), my(0x9B4), mn(0)],
    [my(0x9A8), my(0x99C), my(0x9B0), mn(0)],
    [my(0x9A2), my(0x9A4), my(0x9B4), mn(0)],
    [my(0x99A), my(0x99C), my(0x9B0), mn(0)],
    [my(0x10F5), my(0x9A4), my(0x9B4), mn(0)],
    [my(0x10F1), my(0x99C), my(0x9B0), mn(0)],
    [my(0x111D), my(0x9A4), my(0x9B4), mn(0)],
    [my(0x1119), my(0x99C), my(0x9B0), mn(0)],
];

/// `_bridge_sprite_table_suspension_yellow_inner_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_INNER_SOUTH: BridgeSpriteTable = [
    [my(0x9AB), my(0x9A3), my(0x9B3), mn(0)],
    [my(0x9A7), my(0x99B), my(0x9AF), mn(0)],
    [my(0x9A1), my(0x9A3), my(0x9B3), mn(0)],
    [my(0x999), my(0x99B), my(0x9AF), mn(0)],
    [my(0x10F4), my(0x9A3), my(0x9B3), mn(0)],
    [my(0x10F0), my(0x99B), my(0x9AF), mn(0)],
    [my(0x111C), my(0x9A3), my(0x9B3), mn(0)],
    [my(0x1118), my(0x99B), my(0x9AF), mn(0)],
];

/// `_bridge_sprite_table_suspension_yellow_middle_odd`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_MIDDLE_ODD: BridgeSpriteTable = [
    [my(0x9B6), my(0x9BA), my(0x9BC), mn(0)],
    [my(0x9B5), my(0x9B9), my(0x9BB), mn(0)],
    [my(0x9B8), my(0x9BA), my(0x9BC), mn(0)],
    [my(0x9B7), my(0x9B9), my(0x9BB), mn(0)],
    [my(0x10F7), my(0x9BA), my(0x9BC), mn(0)],
    [my(0x10F6), my(0x9B9), my(0x9BB), mn(0)],
    [my(0x111F), my(0x9BA), my(0x9BC), mn(0)],
    [my(0x111E), my(0x9B9), my(0x9BB), mn(0)],
];

/// `_bridge_sprite_table_suspension_yellow_middle_even`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_MIDDLE_EVEN: BridgeSpriteTable = [
    [my(0x9BD), my(0x9C1), mn(0), mn(0)],
    [my(0x9BE), my(0x9C2), mn(0), mn(0)],
    [my(0x9BF), my(0x9C1), mn(0), mn(0)],
    [my(0x9C0), my(0x9C2), mn(0), mn(0)],
    [my(0x10F8), my(0x9C1), mn(0), mn(0)],
    [my(0x10F9), my(0x9C2), mn(0), mn(0)],
    [my(0x1120), my(0x9C1), mn(0), mn(0)],
    [my(0x1121), my(0x9C2), mn(0), mn(0)],
];

/// `_bridge_sprite_table_generic_yellow_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_GENERIC_YELLOW_HEADS: BridgeSpriteTable = [
    [mn(0x986), mn(0x988), mn(0x985), mn(0x987)],
    [mn(0x98A), mn(0x98C), mn(0x989), mn(0x98B)],
    [my(0x98E), my(0x990), my(0x98D), my(0x98F)],
    [my(0x992), my(0x994), my(0x991), my(0x993)],
    [my(0x10E7), my(0x10E9), my(0x10E6), my(0x10E8)],
    [my(0x10EB), my(0x10ED), my(0x10EA), my(0x10EC)],
    [my(0x110F), my(0x1111), my(0x110E), my(0x1110)],
    [my(0x1113), my(0x1115), my(0x1112), my(0x1114)],
];

/// `_bridge_sprite_table_cantilever_oxide_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_NORTH: BridgeSpriteTable = [
    [mn(0x9CD), mn(0x9D9), mn(0), mn(0)],
    [mn(0x9CE), mn(0x9DA), mn(0), mn(0)],
    [mn(0x9D3), mn(0x9D9), mn(0), mn(0)],
    [mn(0x9D4), mn(0x9DA), mn(0), mn(0)],
    [mn(0x10FC), mn(0x9D9), mn(0), mn(0)],
    [mn(0x10FD), mn(0x9DA), mn(0), mn(0)],
    [mn(0x1124), mn(0x9D9), mn(0), mn(0)],
    [mn(0x1125), mn(0x9DA), mn(0), mn(0)],
];

/// `_bridge_sprite_table_cantilever_oxide_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_SOUTH: BridgeSpriteTable = [
    [mn(0x9CB), mn(0x9D7), mn(0x9DD), mn(0)],
    [mn(0x9D0), mn(0x9DC), mn(0x9E0), mn(0)],
    [mn(0x9D1), mn(0x9D7), mn(0x9DD), mn(0)],
    [mn(0x9D6), mn(0x9DC), mn(0x9E0), mn(0)],
    [mn(0x10FA), mn(0x9D7), mn(0x9DD), mn(0)],
    [mn(0x10FF), mn(0x9DC), mn(0x9E0), mn(0)],
    [mn(0x1122), mn(0x9D7), mn(0x9DD), mn(0)],
    [mn(0x1127), mn(0x9DC), mn(0x9E0), mn(0)],
];

/// `_bridge_sprite_table_cantilever_oxide_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_MIDDLE: BridgeSpriteTable = [
    [mn(0x9CC), mn(0x9D8), mn(0x9DE), mn(0)],
    [mn(0x9CF), mn(0x9DB), mn(0x9DF), mn(0)],
    [mn(0x9D2), mn(0x9D8), mn(0x9DE), mn(0)],
    [mn(0x9D5), mn(0x9DB), mn(0x9DF), mn(0)],
    [mn(0x10FB), mn(0x9D8), mn(0x9DE), mn(0)],
    [mn(0x10FE), mn(0x9DB), mn(0x9DF), mn(0)],
    [mn(0x1123), mn(0x9D8), mn(0x9DE), mn(0)],
    [mn(0x1126), mn(0x9DB), mn(0x9DF), mn(0)],
];

/// `_bridge_sprite_table_cantilever_oxide_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_HEADS: BridgeSpriteTable = [
    [mn(0x986), mn(0x988), mn(0x985), mn(0x987)],
    [mn(0x98A), mn(0x98C), mn(0x989), mn(0x98B)],
    [mn(0x98E), mn(0x990), mn(0x98D), mn(0x98F)],
    [mn(0x992), mn(0x994), mn(0x991), mn(0x993)],
    [mn(0x10E7), mn(0x10E9), mn(0x10E6), mn(0x10E8)],
    [mn(0x10EB), mn(0x10ED), mn(0x10EA), mn(0x10EC)],
    [mn(0x110F), mn(0x1111), mn(0x110E), mn(0x1110)],
    [mn(0x1113), mn(0x1115), mn(0x1112), mn(0x1114)],
];

/// `_bridge_sprite_table_cantilever_brown_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_NORTH: BridgeSpriteTable = [
    [mb(0x9CD), mb(0x9D9), mn(0), mn(0)],
    [mb(0x9CE), mb(0x9DA), mn(0), mn(0)],
    [mb(0x9D3), mb(0x9D9), mn(0), mn(0)],
    [mb(0x9D4), mb(0x9DA), mn(0), mn(0)],
    [mb(0x10FC), mb(0x9D9), mn(0), mn(0)],
    [mb(0x10FD), mb(0x9DA), mn(0), mn(0)],
    [mb(0x1124), mb(0x9D9), mn(0), mn(0)],
    [mb(0x1125), mb(0x9DA), mn(0), mn(0)],
];

/// `_bridge_sprite_table_cantilever_brown_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_SOUTH: BridgeSpriteTable = [
    [mb(0x9CB), mb(0x9D7), mb(0x9DD), mn(0)],
    [mb(0x9D0), mb(0x9DC), mb(0x9E0), mn(0)],
    [mb(0x9D1), mb(0x9D7), mb(0x9DD), mn(0)],
    [mb(0x9D6), mb(0x9DC), mb(0x9E0), mn(0)],
    [mb(0x10FA), mb(0x9D7), mb(0x9DD), mn(0)],
    [mb(0x10FF), mb(0x9DC), mb(0x9E0), mn(0)],
    [mb(0x1122), mb(0x9D7), mb(0x9DD), mn(0)],
    [mb(0x1127), mb(0x9DC), mb(0x9E0), mn(0)],
];

/// `_bridge_sprite_table_cantilever_brown_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_MIDDLE: BridgeSpriteTable = [
    [mb(0x9CC), mb(0x9D8), mb(0x9DE), mn(0)],
    [mb(0x9CF), mb(0x9DB), mb(0x9DF), mn(0)],
    [mb(0x9D2), mb(0x9D8), mb(0x9DE), mn(0)],
    [mb(0x9D5), mb(0x9DB), mb(0x9DF), mn(0)],
    [mb(0x10FB), mb(0x9D8), mb(0x9DE), mn(0)],
    [mb(0x10FE), mb(0x9DB), mb(0x9DF), mn(0)],
    [mb(0x1123), mb(0x9D8), mb(0x9DE), mn(0)],
    [mb(0x1126), mb(0x9DB), mb(0x9DF), mn(0)],
];

/// `_bridge_sprite_table_cantilever_brown_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_HEADS: BridgeSpriteTable = [
    [mn(0x986), mn(0x988), mn(0x985), mn(0x987)],
    [mn(0x98A), mn(0x98C), mn(0x989), mn(0x98B)],
    [mb(0x98E), mb(0x990), mb(0x98D), mb(0x98F)],
    [mb(0x992), mb(0x994), mb(0x991), mb(0x993)],
    [mb(0x10E7), mb(0x10E9), mb(0x10E6), mb(0x10E8)],
    [mb(0x10EB), mb(0x10ED), mb(0x10EA), mb(0x10EC)],
    [mb(0x110F), mb(0x1111), mb(0x110E), mb(0x1110)],
    [mb(0x1113), mb(0x1115), mb(0x1112), mb(0x1114)],
];

/// `_bridge_sprite_table_cantilever_red_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_RED_NORTH: BridgeSpriteTable = [
    [mr(0x9CD), mr(0x9D9), mn(0), mn(0)],
    [mr(0x9CE), mr(0x9DA), mn(0), mn(0)],
    [mr(0x9D3), mr(0x9D9), mn(0), mn(0)],
    [mr(0x9D4), mr(0x9DA), mn(0), mn(0)],
    [mr(0x10FC), mr(0x9D9), mn(0), mn(0)],
    [mr(0x10FD), mr(0x9DA), mn(0), mn(0)],
    [mr(0x1124), mr(0x9D9), mn(0), mn(0)],
    [mr(0x1125), mr(0x9DA), mn(0), mn(0)],
];

/// `_bridge_sprite_table_cantilever_red_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_RED_SOUTH: BridgeSpriteTable = [
    [mr(0x9CB), mr(0x9D7), mr(0x9DD), mn(0)],
    [mr(0x9D0), mr(0x9DC), mr(0x9E0), mn(0)],
    [mr(0x9D1), mr(0x9D7), mr(0x9DD), mn(0)],
    [mr(0x9D6), mr(0x9DC), mr(0x9E0), mn(0)],
    [mr(0x10FA), mr(0x9D7), mr(0x9DD), mn(0)],
    [mr(0x10FF), mr(0x9DC), mr(0x9E0), mn(0)],
    [mr(0x1122), mr(0x9D7), mr(0x9DD), mn(0)],
    [mr(0x1127), mr(0x9DC), mr(0x9E0), mn(0)],
];

/// `_bridge_sprite_table_cantilever_red_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_RED_MIDDLE: BridgeSpriteTable = [
    [mr(0x9CC), mr(0x9D8), mr(0x9DE), mn(0)],
    [mr(0x9CF), mr(0x9DB), mr(0x9DF), mn(0)],
    [mr(0x9D2), mr(0x9D8), mr(0x9DE), mn(0)],
    [mr(0x9D5), mr(0x9DB), mr(0x9DF), mn(0)],
    [mr(0x10FB), mr(0x9D8), mr(0x9DE), mn(0)],
    [mr(0x10FE), mr(0x9DB), mr(0x9DF), mn(0)],
    [mr(0x1123), mr(0x9D8), mr(0x9DE), mn(0)],
    [mr(0x1126), mr(0x9DB), mr(0x9DF), mn(0)],
];

/// `_bridge_sprite_table_cantilever_red_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CANTILEVER_RED_HEADS: BridgeSpriteTable = [
    [mn(0x986), mn(0x988), mn(0x985), mn(0x987)],
    [mn(0x98A), mn(0x98C), mn(0x989), mn(0x98B)],
    [mr(0x98E), mr(0x990), mr(0x98D), mr(0x98F)],
    [mr(0x992), mr(0x994), mr(0x991), mr(0x993)],
    [mr(0x10E7), mr(0x10E9), mr(0x10E6), mr(0x10E8)],
    [mr(0x10EB), mr(0x10ED), mr(0x10EA), mr(0x10EC)],
    [mr(0x110F), mr(0x1111), mr(0x110E), mr(0x1110)],
    [mr(0x1113), mr(0x1115), mr(0x1112), mr(0x1114)],
];

/// `_bridge_sprite_table_wood_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_WOOD_MIDDLE: BridgeSpriteTable = [
    [mn(SPR_BTWDN_RAIL_X_REAR), mn(SPR_BTWDN_X_FRONT), mn(SPR_BTWDN_X_PILLAR), mn(0)],
    [mn(SPR_BTWDN_RAIL_Y_REAR), mn(SPR_BTWDN_Y_FRONT), mn(SPR_BTWDN_Y_PILLAR), mn(0)],
    [mn(SPR_BTWDN_ROAD_X_REAR), mn(SPR_BTWDN_X_FRONT), mn(SPR_BTWDN_X_PILLAR), mn(0)],
    [mn(SPR_BTWDN_ROAD_Y_REAR), mn(SPR_BTWDN_Y_FRONT), mn(SPR_BTWDN_Y_PILLAR), mn(0)],
    [mn(SPR_BTWDN_MONO_X_REAR), mn(SPR_BTWDN_X_FRONT), mn(SPR_BTWDN_X_PILLAR), mn(0)],
    [mn(SPR_BTWDN_MONO_Y_REAR), mn(SPR_BTWDN_Y_FRONT), mn(SPR_BTWDN_Y_PILLAR), mn(0)],
    [mn(SPR_BTWDN_MGLV_X_REAR), mn(SPR_BTWDN_X_FRONT), mn(SPR_BTWDN_X_PILLAR), mn(0)],
    [mn(SPR_BTWDN_MGLV_Y_REAR), mn(SPR_BTWDN_Y_FRONT), mn(SPR_BTWDN_Y_PILLAR), mn(0)],
];

/// `_bridge_sprite_table_wood_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_WOOD_HEADS: BridgeSpriteTable = [
    [mn(SPR_BTWDN_RAIL_X_SLOPE_UP), mn(SPR_BTWDN_RAIL_Y_SLOPE_UP), mn(SPR_BTWDN_RAIL_X_SLOPE_DOWN), mn(SPR_BTWDN_RAIL_Y_SLOPE_DOWN)],
    [mn(SPR_BTWDN_RAIL_RAMP_X_DOWN), mn(SPR_BTWDN_RAIL_RAMP_Y_DOWN), mn(SPR_BTWDN_RAIL_RAMP_X_UP), mn(SPR_BTWDN_RAIL_RAMP_Y_UP)],
    [mn(SPR_BTWDN_ROAD_X_SLOPE_UP), mn(SPR_BTWDN_ROAD_Y_SLOPE_UP), mn(SPR_BTWDN_ROAD_X_SLOPE_DOWN), mn(SPR_BTWDN_ROAD_Y_SLOPE_DOWN)],
    [mn(SPR_BTWDN_ROAD_RAMP_X_DOWN), mn(SPR_BTWDN_ROAD_RAMP_Y_DOWN), mn(SPR_BTWDN_ROAD_RAMP_X_UP), mn(SPR_BTWDN_ROAD_RAMP_Y_UP)],
    [mn(SPR_BTWDN_MONO_X_SLOPE_UP), mn(SPR_BTWDN_MONO_Y_SLOPE_UP), mn(SPR_BTWDN_MONO_X_SLOPE_DOWN), mn(SPR_BTWDN_MONO_Y_SLOPE_DOWN)],
    [mn(SPR_BTWDN_MONO_RAMP_X_DOWN), mn(SPR_BTWDN_MONO_RAMP_Y_DOWN), mn(SPR_BTWDN_MONO_RAMP_X_UP), mn(SPR_BTWDN_MONO_RAMP_Y_UP)],
    [mn(SPR_BTWDN_MGLV_X_SLOPE_UP), mn(SPR_BTWDN_MGLV_Y_SLOPE_UP), mn(SPR_BTWDN_MGLV_X_SLOPE_DOWN), mn(SPR_BTWDN_MGLV_Y_SLOPE_DOWN)],
    [mn(SPR_BTWDN_MGLV_RAMP_X_DOWN), mn(SPR_BTWDN_MGLV_RAMP_Y_DOWN), mn(SPR_BTWDN_MGLV_RAMP_X_UP), mn(SPR_BTWDN_MGLV_RAMP_Y_UP)],
];

/// `_bridge_sprite_table_concrete_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE: BridgeSpriteTable = [
    [mr(SPR_BTCON_RAIL_X), mr(SPR_BTCON_X_FRONT), mn(SPR_BTCON_X_PILLAR), mn(0)],
    [mr(SPR_BTCON_RAIL_Y), mr(SPR_BTCON_Y_FRONT), mn(SPR_BTCON_Y_PILLAR), mn(0)],
    [mr(SPR_BTCON_ROAD_X), mr(SPR_BTCON_X_FRONT), mn(SPR_BTCON_X_PILLAR), mn(0)],
    [mr(SPR_BTCON_ROAD_Y), mr(SPR_BTCON_Y_FRONT), mn(SPR_BTCON_Y_PILLAR), mn(0)],
    [mr(SPR_BTCON_MONO_X), mr(SPR_BTCON_X_FRONT), mn(SPR_BTCON_X_PILLAR), mn(0)],
    [mr(SPR_BTCON_MONO_Y), mr(SPR_BTCON_Y_FRONT), mn(SPR_BTCON_Y_PILLAR), mn(0)],
    [mr(SPR_BTCON_MGLV_X), mr(SPR_BTCON_X_FRONT), mn(SPR_BTCON_X_PILLAR), mn(0)],
    [mr(SPR_BTCON_MGLV_Y), mr(SPR_BTCON_Y_FRONT), mn(SPR_BTCON_Y_PILLAR), mn(0)],
];

/// `_bridge_sprite_table_concrete_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_CONCRETE_HEADS: BridgeSpriteTable = [
    [mn(SPR_BTGEN_RAIL_X_SLOPE_UP), mn(SPR_BTGEN_RAIL_Y_SLOPE_UP), mn(SPR_BTGEN_RAIL_X_SLOPE_DOWN), mn(SPR_BTGEN_RAIL_Y_SLOPE_DOWN)],
    [mn(SPR_BTGEN_RAIL_RAMP_X_DOWN), mn(SPR_BTGEN_RAIL_RAMP_Y_DOWN), mn(SPR_BTGEN_RAIL_RAMP_X_UP), mn(SPR_BTGEN_RAIL_RAMP_Y_UP)],
    [mr(SPR_BTGEN_ROAD_X_SLOPE_UP), mr(SPR_BTGEN_ROAD_Y_SLOPE_UP), mr(SPR_BTGEN_ROAD_X_SLOPE_DOWN), mr(SPR_BTGEN_ROAD_Y_SLOPE_DOWN)],
    [mr(SPR_BTGEN_ROAD_RAMP_X_DOWN), mr(SPR_BTGEN_ROAD_RAMP_Y_DOWN), mr(SPR_BTGEN_ROAD_RAMP_X_UP), mr(SPR_BTGEN_ROAD_RAMP_Y_UP)],
    [mr(SPR_BTGEN_MONO_X_SLOPE_UP), mr(SPR_BTGEN_MONO_Y_SLOPE_UP), mr(SPR_BTGEN_MONO_X_SLOPE_DOWN), mr(SPR_BTGEN_MONO_Y_SLOPE_DOWN)],
    [mr(SPR_BTGEN_MONO_RAMP_X_DOWN), mr(SPR_BTGEN_MONO_RAMP_Y_DOWN), mr(SPR_BTGEN_MONO_RAMP_X_UP), mr(SPR_BTGEN_MONO_RAMP_Y_UP)],
    [mr(SPR_BTGEN_MGLV_X_SLOPE_UP), mr(SPR_BTGEN_MGLV_Y_SLOPE_UP), mr(SPR_BTGEN_MGLV_X_SLOPE_DOWN), mr(SPR_BTGEN_MGLV_Y_SLOPE_DOWN)],
    [mr(SPR_BTGEN_MGLV_RAMP_X_DOWN), mr(SPR_BTGEN_MGLV_RAMP_Y_DOWN), mr(SPR_BTGEN_MGLV_RAMP_X_UP), mr(SPR_BTGEN_MGLV_RAMP_Y_UP)],
];

/// `_bridge_sprite_table_archgirder_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE: BridgeSpriteTable = [
    [mn(SPR_BTSGA_RAIL_X_REAR), mn(SPR_BTSGA_X_FRONT), mn(SPR_BTSGA_X_PILLAR), mn(0)],
    [mn(SPR_BTSGA_RAIL_Y_REAR), mn(SPR_BTSGA_Y_FRONT), mn(SPR_BTSGA_Y_PILLAR), mn(0)],
    [mn(SPR_BTSGA_ROAD_X_REAR), mn(SPR_BTSGA_X_FRONT), mn(SPR_BTSGA_X_PILLAR), mn(0)],
    [mn(SPR_BTSGA_ROAD_Y_REAR), mn(SPR_BTSGA_Y_FRONT), mn(SPR_BTSGA_Y_PILLAR), mn(0)],
    [mn(SPR_BTSGA_MONO_X_REAR), mn(SPR_BTSGA_X_FRONT), mn(SPR_BTSGA_X_PILLAR), mn(0)],
    [mn(SPR_BTSGA_MONO_Y_REAR), mn(SPR_BTSGA_Y_FRONT), mn(SPR_BTSGA_Y_PILLAR), mn(0)],
    [mn(SPR_BTSGA_MGLV_X_REAR), mn(SPR_BTSGA_X_FRONT), mn(SPR_BTSGA_X_PILLAR), mn(0)],
    [mn(SPR_BTSGA_MGLV_Y_REAR), mn(SPR_BTSGA_Y_FRONT), mn(SPR_BTSGA_Y_PILLAR), mn(0)],
];

/// `_bridge_sprite_table_archgirder_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_ARCHGIRDER_HEADS: BridgeSpriteTable = [
    [mn(SPR_BTGEN_RAIL_X_SLOPE_UP), mn(SPR_BTGEN_RAIL_Y_SLOPE_UP), mn(SPR_BTGEN_RAIL_X_SLOPE_DOWN), mn(SPR_BTGEN_RAIL_Y_SLOPE_DOWN)],
    [mn(SPR_BTGEN_RAIL_RAMP_X_DOWN), mn(SPR_BTGEN_RAIL_RAMP_Y_DOWN), mn(SPR_BTGEN_RAIL_RAMP_X_UP), mn(SPR_BTGEN_RAIL_RAMP_Y_UP)],
    [mw(SPR_BTGEN_ROAD_X_SLOPE_UP), mw(SPR_BTGEN_ROAD_Y_SLOPE_UP), mw(SPR_BTGEN_ROAD_X_SLOPE_DOWN), mw(SPR_BTGEN_ROAD_Y_SLOPE_DOWN)],
    [mw(SPR_BTGEN_ROAD_RAMP_X_DOWN), mw(SPR_BTGEN_ROAD_RAMP_Y_DOWN), mw(SPR_BTGEN_ROAD_RAMP_X_UP), mw(SPR_BTGEN_ROAD_RAMP_Y_UP)],
    [mw(SPR_BTGEN_MONO_X_SLOPE_UP), mw(SPR_BTGEN_MONO_Y_SLOPE_UP), mw(SPR_BTGEN_MONO_X_SLOPE_DOWN), mw(SPR_BTGEN_MONO_Y_SLOPE_DOWN)],
    [mw(SPR_BTGEN_MONO_RAMP_X_DOWN), mw(SPR_BTGEN_MONO_RAMP_Y_DOWN), mw(SPR_BTGEN_MONO_RAMP_X_UP), mw(SPR_BTGEN_MONO_RAMP_Y_UP)],
    [mw(SPR_BTGEN_MGLV_X_SLOPE_UP), mw(SPR_BTGEN_MGLV_Y_SLOPE_UP), mw(SPR_BTGEN_MGLV_X_SLOPE_DOWN), mw(SPR_BTGEN_MGLV_Y_SLOPE_DOWN)],
    [mw(SPR_BTGEN_MGLV_RAMP_X_DOWN), mw(SPR_BTGEN_MGLV_RAMP_Y_DOWN), mw(SPR_BTGEN_MGLV_RAMP_X_UP), mw(SPR_BTGEN_MGLV_RAMP_Y_UP)],
];

/// `_bridge_sprite_table_suspension_concrete_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_NORTH: BridgeSpriteTable = [
    [mc(SPR_BTSUS_RAIL_X_REAR_TILE_A), mc(SPR_BTSUS_X_FRONT_TILE_A), mc(SPR_BTSUS_X_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_RAIL_Y_REAR_TILE_A), mc(SPR_BTSUS_Y_FRONT_TILE_A), mc(SPR_BTSUS_Y_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_ROAD_X_REAR_TILE_A), mc(SPR_BTSUS_X_FRONT_TILE_A), mc(SPR_BTSUS_X_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_ROAD_Y_REAR_TILE_A), mc(SPR_BTSUS_Y_FRONT_TILE_A), mc(SPR_BTSUS_Y_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_MONO_X_REAR_TILE_A), mc(SPR_BTSUS_X_FRONT_TILE_A), mc(SPR_BTSUS_X_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_MONO_Y_REAR_TILE_A), mc(SPR_BTSUS_Y_FRONT_TILE_A), mc(SPR_BTSUS_Y_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_MGLV_X_REAR_TILE_A), mc(SPR_BTSUS_X_FRONT_TILE_A), mc(SPR_BTSUS_X_PILLAR_TILE_A), mn(0)],
    [mc(SPR_BTSUS_MGLV_Y_REAR_TILE_A), mc(SPR_BTSUS_Y_FRONT_TILE_A), mc(SPR_BTSUS_Y_PILLAR_TILE_A), mn(0)],
];

/// `_bridge_sprite_table_suspension_concrete_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_SOUTH: BridgeSpriteTable = [
    [mc(SPR_BTSUS_RAIL_X_REAR_TILE_B), mc(SPR_BTSUS_X_FRONT_TILE_B), mc(SPR_BTSUS_X_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_RAIL_Y_REAR_TILE_B), mc(SPR_BTSUS_Y_FRONT_TILE_B), mc(SPR_BTSUS_Y_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_ROAD_X_REAR_TILE_B), mc(SPR_BTSUS_X_FRONT_TILE_B), mc(SPR_BTSUS_X_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_ROAD_Y_REAR_TILE_B), mc(SPR_BTSUS_Y_FRONT_TILE_B), mc(SPR_BTSUS_Y_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_MONO_X_REAR_TILE_B), mc(SPR_BTSUS_X_FRONT_TILE_B), mc(SPR_BTSUS_X_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_MONO_Y_REAR_TILE_B), mc(SPR_BTSUS_Y_FRONT_TILE_B), mc(SPR_BTSUS_Y_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_MGLV_X_REAR_TILE_B), mc(SPR_BTSUS_X_FRONT_TILE_B), mc(SPR_BTSUS_X_PILLAR_TILE_B), mn(0)],
    [mc(SPR_BTSUS_MGLV_Y_REAR_TILE_B), mc(SPR_BTSUS_Y_FRONT_TILE_B), mc(SPR_BTSUS_Y_PILLAR_TILE_B), mn(0)],
];

/// `_bridge_sprite_table_suspension_concrete_inner_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_INNER_NORTH: BridgeSpriteTable = [
    [mc(SPR_BTSUS_RAIL_X_REAR_TILE_C), mc(SPR_BTSUS_X_FRONT_TILE_C), mc(SPR_BTSUS_X_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_RAIL_Y_REAR_TILE_C), mc(SPR_BTSUS_Y_FRONT_TILE_C), mc(SPR_BTSUS_Y_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_ROAD_X_REAR_TILE_C), mc(SPR_BTSUS_X_FRONT_TILE_C), mc(SPR_BTSUS_X_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_ROAD_Y_REAR_TILE_C), mc(SPR_BTSUS_Y_FRONT_TILE_C), mc(SPR_BTSUS_Y_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_MONO_X_REAR_TILE_C), mc(SPR_BTSUS_X_FRONT_TILE_C), mc(SPR_BTSUS_X_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_MONO_Y_REAR_TILE_C), mc(SPR_BTSUS_Y_FRONT_TILE_C), mc(SPR_BTSUS_Y_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_MGLV_X_REAR_TILE_C), mc(SPR_BTSUS_X_FRONT_TILE_C), mc(SPR_BTSUS_X_PILLAR_TILE_C), mn(0)],
    [mc(SPR_BTSUS_MGLV_Y_REAR_TILE_C), mc(SPR_BTSUS_Y_FRONT_TILE_C), mc(SPR_BTSUS_Y_PILLAR_TILE_C), mn(0)],
];

/// `_bridge_sprite_table_suspension_concrete_inner_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_INNER_SOUTH: BridgeSpriteTable = [
    [mc(SPR_BTSUS_RAIL_X_REAR_TILE_D), mc(SPR_BTSUS_X_FRONT_TILE_D), mc(SPR_BTSUS_X_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_RAIL_Y_REAR_TILE_D), mc(SPR_BTSUS_Y_FRONT_TILE_D), mc(SPR_BTSUS_Y_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_ROAD_X_REAR_TILE_D), mc(SPR_BTSUS_X_FRONT_TILE_D), mc(SPR_BTSUS_X_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_ROAD_Y_REAR_TILE_D), mc(SPR_BTSUS_Y_FRONT_TILE_D), mc(SPR_BTSUS_Y_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_MONO_X_REAR_TILE_D), mc(SPR_BTSUS_X_FRONT_TILE_D), mc(SPR_BTSUS_X_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_MONO_Y_REAR_TILE_D), mc(SPR_BTSUS_Y_FRONT_TILE_D), mc(SPR_BTSUS_Y_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_MGLV_X_REAR_TILE_D), mc(SPR_BTSUS_X_FRONT_TILE_D), mc(SPR_BTSUS_X_PILLAR_TILE_D), mn(0)],
    [mc(SPR_BTSUS_MGLV_Y_REAR_TILE_D), mc(SPR_BTSUS_Y_FRONT_TILE_D), mc(SPR_BTSUS_Y_PILLAR_TILE_D), mn(0)],
];

/// `_bridge_sprite_table_suspension_concrete_middle_odd`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_MIDDLE_ODD: BridgeSpriteTable = [
    [mc(SPR_BTSUS_RAIL_X_REAR_TILE_E), mc(SPR_BTSUS_X_FRONT_TILE_E), mc(SPR_BTSUS_X_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_RAIL_Y_REAR_TILE_E), mc(SPR_BTSUS_Y_FRONT_TILE_E), mc(SPR_BTSUS_Y_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_ROAD_X_REAR_TILE_E), mc(SPR_BTSUS_X_FRONT_TILE_E), mc(SPR_BTSUS_X_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_ROAD_Y_REAR_TILE_E), mc(SPR_BTSUS_Y_FRONT_TILE_E), mc(SPR_BTSUS_Y_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_MONO_X_REAR_TILE_E), mc(SPR_BTSUS_X_FRONT_TILE_E), mc(SPR_BTSUS_X_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_MONO_Y_REAR_TILE_E), mc(SPR_BTSUS_Y_FRONT_TILE_E), mc(SPR_BTSUS_Y_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_MGLV_X_REAR_TILE_E), mc(SPR_BTSUS_X_FRONT_TILE_E), mc(SPR_BTSUS_X_PILLAR_TILE_E), mn(0)],
    [mc(SPR_BTSUS_MGLV_Y_REAR_TILE_E), mc(SPR_BTSUS_Y_FRONT_TILE_E), mc(SPR_BTSUS_Y_PILLAR_TILE_E), mn(0)],
];

/// `_bridge_sprite_table_suspension_concrete_middle_even`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_MIDDLE_EVEN: BridgeSpriteTable = [
    [mc(SPR_BTSUS_RAIL_X_REAR_TILE_F), mc(SPR_BTSUS_X_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_RAIL_Y_REAR_TILE_F), mc(SPR_BTSUS_Y_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_ROAD_X_REAR_TILE_F), mc(SPR_BTSUS_X_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_ROAD_Y_REAR_TILE_F), mc(SPR_BTSUS_Y_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_MONO_X_REAR_TILE_F), mc(SPR_BTSUS_X_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_MONO_Y_REAR_TILE_F), mc(SPR_BTSUS_Y_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_MGLV_X_REAR_TILE_F), mc(SPR_BTSUS_X_FRONT), mn(0), mn(0)],
    [mc(SPR_BTSUS_MGLV_Y_REAR_TILE_F), mc(SPR_BTSUS_Y_FRONT), mn(0), mn(0)],
];

/// `_bridge_sprite_table_generic_concrete_heads`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_GENERIC_CONCRETE_HEADS: BridgeSpriteTable = [
    [mn(SPR_BTGEN_RAIL_X_SLOPE_UP), mn(SPR_BTGEN_RAIL_Y_SLOPE_UP), mn(SPR_BTGEN_RAIL_X_SLOPE_DOWN), mn(SPR_BTGEN_RAIL_Y_SLOPE_DOWN)],
    [mn(SPR_BTGEN_RAIL_RAMP_X_DOWN), mn(SPR_BTGEN_RAIL_RAMP_Y_DOWN), mn(SPR_BTGEN_RAIL_RAMP_X_UP), mn(SPR_BTGEN_RAIL_RAMP_Y_UP)],
    [mc(SPR_BTGEN_ROAD_X_SLOPE_UP), mc(SPR_BTGEN_ROAD_Y_SLOPE_UP), mc(SPR_BTGEN_ROAD_X_SLOPE_DOWN), mc(SPR_BTGEN_ROAD_Y_SLOPE_DOWN)],
    [mc(SPR_BTGEN_ROAD_RAMP_X_DOWN), mc(SPR_BTGEN_ROAD_RAMP_Y_DOWN), mc(SPR_BTGEN_ROAD_RAMP_X_UP), mc(SPR_BTGEN_ROAD_RAMP_Y_UP)],
    [mc(SPR_BTGEN_MONO_X_SLOPE_UP), mc(SPR_BTGEN_MONO_Y_SLOPE_UP), mc(SPR_BTGEN_MONO_X_SLOPE_DOWN), mc(SPR_BTGEN_MONO_Y_SLOPE_DOWN)],
    [mc(SPR_BTGEN_MONO_RAMP_X_DOWN), mc(SPR_BTGEN_MONO_RAMP_Y_DOWN), mc(SPR_BTGEN_MONO_RAMP_X_UP), mc(SPR_BTGEN_MONO_RAMP_Y_UP)],
    [mc(SPR_BTGEN_MGLV_X_SLOPE_UP), mc(SPR_BTGEN_MGLV_Y_SLOPE_UP), mc(SPR_BTGEN_MGLV_X_SLOPE_DOWN), mc(SPR_BTGEN_MGLV_Y_SLOPE_DOWN)],
    [mc(SPR_BTGEN_MGLV_RAMP_X_DOWN), mc(SPR_BTGEN_MGLV_RAMP_Y_DOWN), mc(SPR_BTGEN_MGLV_RAMP_X_UP), mc(SPR_BTGEN_MGLV_RAMP_Y_UP)],
];

/// `_bridge_sprite_table_girder_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE: BridgeSpriteTable = [
    [mn(0x9F9), mn(0x9FD), mn(0x9C9), mn(0)],
    [mn(0x9FA), mn(0x9FE), mn(0x9CA), mn(0)],
    [mn(0x9FB), mn(0x9FD), mn(0x9C9), mn(0)],
    [mn(0x9FC), mn(0x9FE), mn(0x9CA), mn(0)],
    [mn(0x110A), mn(0x9FD), mn(0x9C9), mn(0)],
    [mn(0x110B), mn(0x9FE), mn(0x9CA), mn(0)],
    [mn(0x1132), mn(0x9FD), mn(0x9C9), mn(0)],
    [mn(0x1133), mn(0x9FE), mn(0x9CA), mn(0)],
];

/// `_bridge_sprite_table_tubular_oxide_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_NORTH: BridgeSpriteTable = [
    [mn(0xA0B), mn(0xA01), mn(0), mn(0)],
    [mn(0xA0C), mn(0xA02), mn(0), mn(0)],
    [mn(0xA11), mn(0xA01), mn(0), mn(0)],
    [mn(0xA12), mn(0xA02), mn(0), mn(0)],
    [mn(0xA17), mn(0xA01), mn(0), mn(0)],
    [mn(0xA18), mn(0xA02), mn(0), mn(0)],
    [mn(0xA1D), mn(0xA01), mn(0), mn(0)],
    [mn(0xA1E), mn(0xA02), mn(0), mn(0)],
];

/// `_bridge_sprite_table_tubular_oxide_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_SOUTH: BridgeSpriteTable = [
    [mn(0xA09), mn(0x9FF), mn(0xA05), mn(0)],
    [mn(0xA0E), mn(0xA04), mn(0xA08), mn(0)],
    [mn(0xA0F), mn(0x9FF), mn(0xA05), mn(0)],
    [mn(0xA14), mn(0xA04), mn(0xA08), mn(0)],
    [mn(0xA15), mn(0x9FF), mn(0xA05), mn(0)],
    [mn(0xA1A), mn(0xA04), mn(0xA08), mn(0)],
    [mn(0xA1B), mn(0x9FF), mn(0xA05), mn(0)],
    [mn(0xA20), mn(0xA04), mn(0xA08), mn(0)],
];

/// `_bridge_sprite_table_tubular_oxide_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_MIDDLE: BridgeSpriteTable = [
    [mn(0xA0A), mn(0xA00), mn(0xA06), mn(0)],
    [mn(0xA0D), mn(0xA03), mn(0xA07), mn(0)],
    [mn(0xA10), mn(0xA00), mn(0xA06), mn(0)],
    [mn(0xA13), mn(0xA03), mn(0xA07), mn(0)],
    [mn(0xA16), mn(0xA00), mn(0xA06), mn(0)],
    [mn(0xA19), mn(0xA03), mn(0xA07), mn(0)],
    [mn(0xA1C), mn(0xA00), mn(0xA06), mn(0)],
    [mn(0xA1F), mn(0xA03), mn(0xA07), mn(0)],
];

/// `_bridge_sprite_table_tubular_yellow_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_NORTH: BridgeSpriteTable = [
    [my(0xA0B), my(0xA01), mn(0), mn(0)],
    [my(0xA0C), my(0xA02), mn(0), mn(0)],
    [my(0xA11), my(0xA01), mn(0), mn(0)],
    [my(0xA12), my(0xA02), mn(0), mn(0)],
    [my(0xA17), my(0xA01), mn(0), mn(0)],
    [my(0xA18), my(0xA02), mn(0), mn(0)],
    [my(0xA1D), my(0xA01), mn(0), mn(0)],
    [my(0xA1E), my(0xA02), mn(0), mn(0)],
];

/// `_bridge_sprite_table_tubular_yellow_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_SOUTH: BridgeSpriteTable = [
    [my(0xA09), my(0x9FF), my(0xA05), mn(0)],
    [my(0xA0E), my(0xA04), my(0xA08), mn(0)],
    [my(0xA0F), my(0x9FF), my(0xA05), mn(0)],
    [my(0xA14), my(0xA04), my(0xA08), mn(0)],
    [my(0xA15), my(0x9FF), my(0xA05), mn(0)],
    [my(0xA1A), my(0xA04), my(0xA08), mn(0)],
    [my(0xA1B), my(0x9FF), my(0xA05), mn(0)],
    [my(0xA20), my(0xA04), my(0xA08), mn(0)],
];

/// `_bridge_sprite_table_tubular_yellow_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_MIDDLE: BridgeSpriteTable = [
    [my(0xA0A), my(0xA00), my(0xA06), mn(0)],
    [my(0xA0D), my(0xA03), my(0xA07), mn(0)],
    [my(0xA10), my(0xA00), my(0xA06), mn(0)],
    [my(0xA13), my(0xA03), my(0xA07), mn(0)],
    [my(0xA16), my(0xA00), my(0xA06), mn(0)],
    [my(0xA19), my(0xA03), my(0xA07), mn(0)],
    [my(0xA1C), my(0xA00), my(0xA06), mn(0)],
    [my(0xA1F), my(0xA03), my(0xA07), mn(0)],
];

/// `_bridge_sprite_table_tubular_silicon_north`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_NORTH: BridgeSpriteTable = [
    [mc(0xA0B), mc(0xA01), mn(0), mn(0)],
    [mc(0xA0C), mc(0xA02), mn(0), mn(0)],
    [mc(0xA11), mc(0xA01), mn(0), mn(0)],
    [mc(0xA12), mc(0xA02), mn(0), mn(0)],
    [mc(0xA17), mc(0xA01), mn(0), mn(0)],
    [mc(0xA18), mc(0xA02), mn(0), mn(0)],
    [mc(0xA1D), mc(0xA01), mn(0), mn(0)],
    [mc(0xA1E), mc(0xA02), mn(0), mn(0)],
];

/// `_bridge_sprite_table_tubular_silicon_south`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_SOUTH: BridgeSpriteTable = [
    [mc(0xA09), mc(0x9FF), mc(0xA05), mn(0)],
    [mc(0xA0E), mc(0xA04), mc(0xA08), mn(0)],
    [mc(0xA0F), mc(0x9FF), mc(0xA05), mn(0)],
    [mc(0xA14), mc(0xA04), mc(0xA08), mn(0)],
    [mc(0xA15), mc(0x9FF), mc(0xA05), mn(0)],
    [mc(0xA1A), mc(0xA04), mc(0xA08), mn(0)],
    [mc(0xA1B), mc(0x9FF), mc(0xA05), mn(0)],
    [mc(0xA20), mc(0xA04), mc(0xA08), mn(0)],
];

/// `_bridge_sprite_table_tubular_silicon_middle`.
#[rustfmt::skip]
static BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_MIDDLE: BridgeSpriteTable = [
    [mc(0xA0A), mc(0xA00), mc(0xA06), mn(0)],
    [mc(0xA0D), mc(0xA03), mc(0xA07), mn(0)],
    [mc(0xA10), mc(0xA00), mc(0xA06), mn(0)],
    [mc(0xA13), mc(0xA03), mc(0xA07), mn(0)],
    [mc(0xA16), mc(0xA00), mc(0xA06), mn(0)],
    [mc(0xA19), mc(0xA03), mc(0xA07), mn(0)],
    [mc(0xA1C), mc(0xA00), mc(0xA06), mn(0)],
    [mc(0xA1F), mc(0xA03), mc(0xA07), mn(0)],
];

/// `_bridge_sprite_table_archgirder`.
static BRIDGE_SPRITE_TABLE_ARCHGIRDER: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER_HEADS,
];

/// `_bridge_sprite_table_suspension_oxide`.
static BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_NORTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_SOUTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_INNER_NORTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_INNER_SOUTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE_MIDDLE_ODD,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_MIDDLE_EVEN,
    &BRIDGE_SPRITE_TABLE_GENERIC_OXIDE_HEADS,
];

/// `_bridge_sprite_table_suspension_yellow`.
static BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_NORTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_SOUTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_INNER_NORTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_INNER_SOUTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_MIDDLE_ODD,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW_MIDDLE_EVEN,
    &BRIDGE_SPRITE_TABLE_GENERIC_YELLOW_HEADS,
];

/// `_bridge_sprite_table_suspension_concrete`.
static BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_NORTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_SOUTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_INNER_NORTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_INNER_SOUTH,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_MIDDLE_ODD,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE_MIDDLE_EVEN,
    &BRIDGE_SPRITE_TABLE_GENERIC_CONCRETE_HEADS,
];

/// `_bridge_sprite_table_cantilever_oxide`.
static BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_NORTH,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_SOUTH,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE_HEADS,
];

/// `_bridge_sprite_table_cantilever_brown`.
static BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_NORTH,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_SOUTH,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN_HEADS,
];

/// `_bridge_sprite_table_cantilever_red`.
static BRIDGE_SPRITE_TABLE_CANTILEVER_RED: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_NORTH,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_SOUTH,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED_HEADS,
];

/// `_bridge_sprite_table_wood`.
static BRIDGE_SPRITE_TABLE_WOOD: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_WOOD_MIDDLE,
    &BRIDGE_SPRITE_TABLE_WOOD_MIDDLE,
    &BRIDGE_SPRITE_TABLE_WOOD_MIDDLE,
    &BRIDGE_SPRITE_TABLE_WOOD_MIDDLE,
    &BRIDGE_SPRITE_TABLE_WOOD_MIDDLE,
    &BRIDGE_SPRITE_TABLE_WOOD_MIDDLE,
    &BRIDGE_SPRITE_TABLE_WOOD_HEADS,
];

/// `_bridge_sprite_table_concrete`.
static BRIDGE_SPRITE_TABLE_CONCRETE: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CONCRETE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_CONCRETE_HEADS,
];

/// `_bridge_sprite_table_girder`.
static BRIDGE_SPRITE_TABLE_GIRDER: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GIRDER_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GENERIC_OXIDE_HEADS,
];

/// `_bridge_sprite_table_tubular_oxide`.
static BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_NORTH,
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_SOUTH,
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GENERIC_OXIDE_HEADS,
];

/// `_bridge_sprite_table_tubular_yellow`.
static BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_NORTH,
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_SOUTH,
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GENERIC_YELLOW_HEADS,
];

/// `_bridge_sprite_table_tubular_silicon`.
static BRIDGE_SPRITE_TABLE_TUBULAR_SILICON: BridgeSpritePieces = [
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_NORTH,
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_SOUTH,
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_MIDDLE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON_MIDDLE,
    &BRIDGE_SPRITE_TABLE_GENERIC_CONCRETE_HEADS,
];

/// `_bridge_sprite_table`: the sprites of each original bridge.
pub(crate) static BRIDGE_SPRITE_TABLE: [&BridgeSpritePieces; MAX_BRIDGES as usize] = [
    &BRIDGE_SPRITE_TABLE_WOOD,
    &BRIDGE_SPRITE_TABLE_CONCRETE,
    &BRIDGE_SPRITE_TABLE_ARCHGIRDER,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_CONCRETE,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_OXIDE,
    &BRIDGE_SPRITE_TABLE_SUSPENSION_YELLOW,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_OXIDE,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_BROWN,
    &BRIDGE_SPRITE_TABLE_CANTILEVER_RED,
    &BRIDGE_SPRITE_TABLE_GIRDER,
    &BRIDGE_SPRITE_TABLE_TUBULAR_OXIDE,
    &BRIDGE_SPRITE_TABLE_TUBULAR_YELLOW,
    &BRIDGE_SPRITE_TABLE_TUBULAR_SILICON,
];

/// The parameters of the macro `MBR`, in its order: the data that defines each bridge in the
/// game.
struct Mbr {
    /// Year of availability.
    y: i32,
    /// Minimum length (not counting bridge heads).
    mnl: u8,
    /// Maximum length (not counting bridge heads).
    mxl: u16,
    /// Price multiplier.
    p: u16,
    /// Maximum speed allowed (1 unit = 1/1.6 mph = 1 km-ish/h).
    mxs: u16,
    /// Sprite to use in purchase GUI.
    spr: SpriteID,
    /// Palette for the sprite in purchase GUI.
    plt: PaletteID,
    /// Description of the bridge in purchase GUI.
    dsc: StringID,
    /// Description of the rail bridge in query tool.
    nrl: StringID,
    /// Description of the road bridge in query tool.
    nrd: StringID,
    /// Pillar flags of the middle pieces.
    pillars: BridgeMiddlePillarFlags,
}

/// The macro `MBR`: an original bridge, with no sprite table and no flags.
const fn mbr(m: &Mbr) -> BridgeSpec {
    BridgeSpec {
        avail_year: CalendarYear::from_base(m.y),
        min_length: m.mnl,
        max_length: m.mxl,
        price: m.p,
        speed: m.mxs,
        sprite: m.spr,
        pal: m.plt,
        material: m.dsc,
        transport_name: [m.nrl, m.nrd],
        sprite_table: NativeVec::new(),
        flags: 0,
        ctrl_flags: ControlFlags::EMPTY,
        pillar_flags: m.pillars,
    }
}

/// `BridgePillarFlags{a, b}`.
const fn pillars(a: BridgePillarFlag, b: BridgePillarFlag) -> BridgePillarFlags {
    BridgePillarFlags::EMPTY.set(a).set(b)
}

/// `BRIDGEPILLARFLAGS_ALL_CORNERS`.
pub(crate) const BRIDGEPILLARFLAGS_ALL_CORNERS: BridgePillarFlags = BridgePillarFlags::EMPTY
    .set(BridgePillarFlag::CornerW)
    .set(BridgePillarFlag::CornerS)
    .set(BridgePillarFlag::CornerE)
    .set(BridgePillarFlag::CornerN);
/// `{CornerW, CornerS}`.
const WS: BridgePillarFlags = pillars(BridgePillarFlag::CornerW, BridgePillarFlag::CornerS);
/// `{CornerS, CornerE}`.
const SE: BridgePillarFlags = pillars(BridgePillarFlag::CornerS, BridgePillarFlag::CornerE);
/// `{CornerE, CornerN}`.
const EN: BridgePillarFlags = pillars(BridgePillarFlag::CornerE, BridgePillarFlag::CornerN);
/// `{CornerW, CornerN}`.
const WN: BridgePillarFlags = pillars(BridgePillarFlag::CornerW, BridgePillarFlag::CornerN);

/// Pillar flags for bridges which have pillars on the all corners on each piece.
const ALL_PILLARS: BridgeMiddlePillarFlags =
    [[BRIDGEPILLARFLAGS_ALL_CORNERS, BRIDGEPILLARFLAGS_ALL_CORNERS]; MIDDLE_PIECES];

/// Pillar flags for suspension style bridges.
const SUSPENSION_PILLARS: BridgeMiddlePillarFlags = [
    [WS, SE],
    [EN, WN],
    [EN, WN],
    [WS, SE],
    [BRIDGEPILLARFLAGS_ALL_CORNERS, BRIDGEPILLARFLAGS_ALL_CORNERS],
    [BridgePillarFlags::EMPTY, BridgePillarFlags::EMPTY],
];

/// Pillar flags for cantilever style bridges.
const CANTILEVER_PILLARS: BridgeMiddlePillarFlags = [
    [BridgePillarFlags::EMPTY, BridgePillarFlags::EMPTY],
    [EN, WN],
    [EN, WN],
    [EN, WN],
    [EN, WN],
    [EN, WN],
];

/// `_orig_bridge`: the specifications `ResetBridges` restores.
pub(crate) const ORIG_BRIDGE: [BridgeSpec; MAX_BRIDGES as usize] = [
    mbr(&Mbr {
        y: 0,
        mnl: 0,
        mxl: 0xFFFF,
        p: 80,
        mxs: 32,
        spr: 0xA24,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_WOODEN,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_WOODEN,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_WOODEN,
        pillars: ALL_PILLARS,
    }),
    mbr(&Mbr {
        y: 0,
        mnl: 0,
        mxl: 2,
        p: 112,
        mxs: 48,
        spr: 0xA26,
        plt: PALETTE_TO_STRUCT_RED,
        dsc: STR_BRIDGE_NAME_CONCRETE,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_CONCRETE,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_CONCRETE,
        pillars: ALL_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 0,
        mxl: 5,
        p: 144,
        mxs: 64,
        spr: 0xA25,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_GIRDER_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_GIRDER_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_GIRDER_STEEL,
        pillars: ALL_PILLARS,
    }),
    mbr(&Mbr {
        y: 0,
        mnl: 2,
        mxl: 10,
        p: 168,
        mxs: 80,
        spr: 0xA22,
        plt: PALETTE_TO_STRUCT_CONCRETE,
        dsc: STR_BRIDGE_NAME_SUSPENSION_CONCRETE,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_CONCRETE,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_CONCRETE,
        pillars: SUSPENSION_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 3,
        mxl: 0xFFFF,
        p: 185,
        mxs: 96,
        spr: 0xA22,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_SUSPENSION_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_STEEL,
        pillars: SUSPENSION_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 3,
        mxl: 0xFFFF,
        p: 192,
        mxs: 112,
        spr: 0xA22,
        plt: PALETTE_TO_STRUCT_YELLOW,
        dsc: STR_BRIDGE_NAME_SUSPENSION_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_STEEL,
        pillars: SUSPENSION_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 3,
        mxl: 7,
        p: 224,
        mxs: 160,
        spr: 0xA23,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_CANTILEVER_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_CANTILEVER_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_CANTILEVER_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 3,
        mxl: 8,
        p: 232,
        mxs: 208,
        spr: 0xA23,
        plt: PALETTE_TO_STRUCT_BROWN,
        dsc: STR_BRIDGE_NAME_CANTILEVER_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_CANTILEVER_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_CANTILEVER_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 3,
        mxl: 9,
        p: 248,
        mxs: 240,
        spr: 0xA23,
        plt: PALETTE_TO_STRUCT_RED,
        dsc: STR_BRIDGE_NAME_CANTILEVER_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_CANTILEVER_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_CANTILEVER_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&Mbr {
        y: 1930,
        mnl: 0,
        mxl: 2,
        p: 240,
        mxs: 256,
        spr: 0xA27,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_GIRDER_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_GIRDER_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_GIRDER_STEEL,
        pillars: ALL_PILLARS,
    }),
    mbr(&Mbr {
        y: 1995,
        mnl: 2,
        mxl: 0xFFFF,
        p: 255,
        mxs: 320,
        spr: 0xA28,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_TUBULAR_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_TUBULAR_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_TUBULAR_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&Mbr {
        y: 2005,
        mnl: 2,
        mxl: 0xFFFF,
        p: 380,
        mxs: 512,
        spr: 0xA28,
        plt: PALETTE_TO_STRUCT_YELLOW,
        dsc: STR_BRIDGE_NAME_TUBULAR_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_TUBULAR_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_TUBULAR_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&Mbr {
        y: 2010,
        mnl: 2,
        mxl: 0xFFFF,
        p: 510,
        mxs: 608,
        spr: 0xA28,
        plt: PALETTE_TO_STRUCT_CONCRETE,
        dsc: STR_BRIDGE_TUBULAR_SILICON,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_TUBULAR_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_TUBULAR_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
];
