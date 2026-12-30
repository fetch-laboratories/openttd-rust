/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/station_land.h`: sprites to use and how to display them for station tiles.

use crate::bridge_type::{BridgePillarFlag, BridgePillarFlags, BridgeableTileInfo};
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::slope_type::Slope;
use crate::sprite::{DrawTileSeqStruct, DrawTileSprites, SpriteBounds};
use crate::sprites::{
    PAL_NONE, PALETTE_MODIFIER_COLOUR, PALETTE_MODIFIER_TRANSPARENT, PALETTE_TO_TRANSPARENT,
    SPR_AIRFIELD_APRON_A, SPR_AIRFIELD_APRON_B, SPR_AIRFIELD_APRON_C, SPR_AIRFIELD_APRON_D,
    SPR_AIRFIELD_HANGAR_FRONT, SPR_AIRFIELD_HANGAR_REAR, SPR_AIRFIELD_RUNWAY_FAR_END,
    SPR_AIRFIELD_RUNWAY_MIDDLE, SPR_AIRFIELD_RUNWAY_NEAR_END, SPR_AIRFIELD_TERM_A,
    SPR_AIRFIELD_TERM_B, SPR_AIRFIELD_TERM_C_BUILD, SPR_AIRFIELD_TERM_C_GROUND,
    SPR_AIRFIELD_WIND_1, SPR_AIRFIELD_WIND_2, SPR_AIRFIELD_WIND_3, SPR_AIRFIELD_WIND_4,
    SPR_AIRPORT_AIRCRAFT_STAND, SPR_AIRPORT_APRON, SPR_AIRPORT_CONCOURSE, SPR_AIRPORT_FENCE_X,
    SPR_AIRPORT_FENCE_Y, SPR_AIRPORT_HANGAR_FRONT, SPR_AIRPORT_HANGAR_REAR,
    SPR_AIRPORT_HELIDEPOT_OFFICE, SPR_AIRPORT_HELIPAD, SPR_AIRPORT_JETWAY_1, SPR_AIRPORT_JETWAY_2,
    SPR_AIRPORT_JETWAY_3, SPR_AIRPORT_PASSENGER_TUNNEL, SPR_AIRPORT_RADAR_1, SPR_AIRPORT_RADAR_2,
    SPR_AIRPORT_RADAR_3, SPR_AIRPORT_RADAR_4, SPR_AIRPORT_RADAR_5, SPR_AIRPORT_RADAR_6,
    SPR_AIRPORT_RADAR_7, SPR_AIRPORT_RADAR_8, SPR_AIRPORT_RADAR_9, SPR_AIRPORT_RADAR_A,
    SPR_AIRPORT_RADAR_B, SPR_AIRPORT_RADAR_C, SPR_AIRPORT_RUNWAY_END, SPR_AIRPORT_RUNWAY_EXIT_A,
    SPR_AIRPORT_RUNWAY_EXIT_B, SPR_AIRPORT_RUNWAY_EXIT_C, SPR_AIRPORT_RUNWAY_EXIT_D,
    SPR_AIRPORT_TAXIWAY_EW_CTR, SPR_AIRPORT_TAXIWAY_EW_NORTH, SPR_AIRPORT_TAXIWAY_EW_SOUTH,
    SPR_AIRPORT_TAXIWAY_NS_CTR, SPR_AIRPORT_TAXIWAY_NS_EAST, SPR_AIRPORT_TAXIWAY_NS_WEST,
    SPR_AIRPORT_TAXIWAY_XING_EAST, SPR_AIRPORT_TAXIWAY_XING_SOUTH, SPR_AIRPORT_TAXIWAY_XING_WEST,
    SPR_AIRPORT_TERMINAL_A, SPR_AIRPORT_TERMINAL_B, SPR_AIRPORT_TERMINAL_C, SPR_AIRPORT_TOWER,
    SPR_BUS_STOP_DT_X_E, SPR_BUS_STOP_DT_X_W, SPR_BUS_STOP_DT_Y_E, SPR_BUS_STOP_DT_Y_W,
    SPR_BUS_STOP_NE_BUILD_A, SPR_BUS_STOP_NE_BUILD_B, SPR_BUS_STOP_NE_BUILD_C,
    SPR_BUS_STOP_NE_GROUND, SPR_BUS_STOP_NW_BUILD_A, SPR_BUS_STOP_NW_BUILD_B,
    SPR_BUS_STOP_NW_BUILD_C, SPR_BUS_STOP_NW_GROUND, SPR_BUS_STOP_SE_BUILD_A,
    SPR_BUS_STOP_SE_BUILD_B, SPR_BUS_STOP_SE_BUILD_C, SPR_BUS_STOP_SE_GROUND,
    SPR_BUS_STOP_SW_BUILD_A, SPR_BUS_STOP_SW_BUILD_B, SPR_BUS_STOP_SW_BUILD_C,
    SPR_BUS_STOP_SW_GROUND, SPR_DOCK_FLAT_X, SPR_DOCK_FLAT_Y, SPR_DOCK_SLOPE_NE, SPR_DOCK_SLOPE_NW,
    SPR_DOCK_SLOPE_SE, SPR_DOCK_SLOPE_SW, SPR_FLAT_GRASS_TILE, SPR_FLAT_WATER_TILE, SPR_GRASS_LEFT,
    SPR_GRASS_RIGHT, SPR_HELIPORT, SPR_IMG_BUOY, SPR_NEWHELIPAD, SPR_RAIL_PLATFORM_BUILDING_X,
    SPR_RAIL_PLATFORM_BUILDING_Y, SPR_RAIL_PLATFORM_PILLARS_X_FRONT,
    SPR_RAIL_PLATFORM_PILLARS_X_REAR, SPR_RAIL_PLATFORM_PILLARS_Y_FRONT,
    SPR_RAIL_PLATFORM_PILLARS_Y_REAR, SPR_RAIL_PLATFORM_X_FRONT, SPR_RAIL_PLATFORM_X_REAR,
    SPR_RAIL_PLATFORM_Y_FRONT, SPR_RAIL_PLATFORM_Y_REAR, SPR_RAIL_ROOF_GLASS_X_TILE_A,
    SPR_RAIL_ROOF_GLASS_X_TILE_B, SPR_RAIL_ROOF_GLASS_Y_TILE_A, SPR_RAIL_ROOF_GLASS_Y_TILE_B,
    SPR_RAIL_ROOF_STRUCTURE_X_TILE_A, SPR_RAIL_ROOF_STRUCTURE_X_TILE_B,
    SPR_RAIL_ROOF_STRUCTURE_Y_TILE_A, SPR_RAIL_ROOF_STRUCTURE_Y_TILE_B, SPR_RAIL_TRACK_X,
    SPR_RAIL_TRACK_Y, SPR_ROAD_PAVED_STRAIGHT_X, SPR_ROAD_PAVED_STRAIGHT_Y, SPR_ROAD_WAYPOINT_X_E,
    SPR_ROAD_WAYPOINT_X_W, SPR_ROAD_WAYPOINT_Y_E, SPR_ROAD_WAYPOINT_Y_W, SPR_SHORE_BASE,
    SPR_TRANSMITTER, SPR_TRUCK_STOP_DT_X_E, SPR_TRUCK_STOP_DT_X_W, SPR_TRUCK_STOP_DT_Y_E,
    SPR_TRUCK_STOP_DT_Y_W, SPR_TRUCK_STOP_NE_BUILD_A, SPR_TRUCK_STOP_NE_BUILD_B,
    SPR_TRUCK_STOP_NE_BUILD_C, SPR_TRUCK_STOP_NE_GROUND, SPR_TRUCK_STOP_NW_BUILD_A,
    SPR_TRUCK_STOP_NW_BUILD_B, SPR_TRUCK_STOP_NW_BUILD_C, SPR_TRUCK_STOP_NW_GROUND,
    SPR_TRUCK_STOP_SE_BUILD_A, SPR_TRUCK_STOP_SE_BUILD_B, SPR_TRUCK_STOP_SE_BUILD_C,
    SPR_TRUCK_STOP_SE_GROUND, SPR_TRUCK_STOP_SW_BUILD_A, SPR_TRUCK_STOP_SW_BUILD_B,
    SPR_TRUCK_STOP_SW_BUILD_C, SPR_TRUCK_STOP_SW_GROUND, SPR_WAYPOINT_X_1, SPR_WAYPOINT_X_2,
    SPR_WAYPOINT_Y_1, SPR_WAYPOINT_Y_2,
};
use crate::station_type::StationType;

type F = BridgePillarFlag;

/// `1U << PALETTE_MODIFIER_COLOUR`.
const COLOUR: SpriteID = 1 << PALETTE_MODIFIER_COLOUR;
/// `1U << PALETTE_MODIFIER_TRANSPARENT`.
const TRANSPARENT: SpriteID = 1 << PALETTE_MODIFIER_TRANSPARENT;

/// The macro `TILE_SEQ_LINE_PAL`: an image with a palette in a sequence, from its offset, its size,
/// the sprite to draw and the palette sprite.
const fn tile_seq_line_pal(
    origin: [i8; 3],
    extent: [u8; 3],
    img: SpriteID,
    pal: PaletteID,
) -> DrawTileSeqStruct {
    let bounds = SpriteBounds::new(origin, extent);
    DrawTileSeqStruct {
        origin: bounds.origin,
        extent: bounds.extent,
        offset: bounds.offset,
        image: PalSpriteID::new(img, pal),
    }
}

/// The macro `TILE_SEQ_LINE`: an image without a palette in a sequence.
const fn tile_seq_line(origin: [i8; 3], extent: [u8; 3], img: SpriteID) -> DrawTileSeqStruct {
    tile_seq_line_pal(origin, extent, img, PAL_NONE)
}

/// The macro `TILE_SEQ_CHILD`: an image without bounding box, from its screen offset from the
/// parent sprite.
const fn tile_seq_child(dx: i8, dy: i8, img: SpriteID, pal: PaletteID) -> DrawTileSeqStruct {
    tile_seq_line_pal([dx, dy, i8::MIN], [0, 0, 0], img, pal)
}

/// The macro `TILE_SEQ_GROUND`: an additional ground sprite, from its offset. These need to be at
/// the front of a sequence.
const fn tile_seq_ground([dx, dy, dz]: [i8; 3], img: SpriteID) -> DrawTileSeqStruct {
    tile_seq_child(2 * (dy - dx), dx + dy - dz, img, PAL_NONE)
}

/// The macro `TILE_SPRITE_NULL`: a layout that is not drawn.
const TILE_SPRITE_NULL: DrawTileSprites = DrawTileSprites::new(0, &[]);

/// The least height of a bridge above a layout, and the pillars that it disallows.
const fn allowed(height: u8, pillars: &[BridgePillarFlag]) -> BridgeableTileInfo {
    let mut disallowed_pillars = BridgePillarFlags::EMPTY;
    let mut i = 0;
    while i < pillars.len() {
        disallowed_pillars = disallowed_pillars.set(pillars[i]);
        i += 1;
    }
    BridgeableTileInfo {
        height,
        disallowed_pillars,
    }
}

/// `_station_display_datas_0`.
static STATION_DISPLAY_DATAS_0: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 5, 2], SPR_RAIL_PLATFORM_X_REAR | COLOUR),
    tile_seq_line([0, 11, 0], [16, 5, 2], SPR_RAIL_PLATFORM_X_FRONT | COLOUR),
];

/// `_station_display_datas_1`.
static STATION_DISPLAY_DATAS_1: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [5, 16, 2], SPR_RAIL_PLATFORM_Y_REAR | COLOUR),
    tile_seq_line([11, 0, 0], [5, 16, 2], SPR_RAIL_PLATFORM_Y_FRONT | COLOUR),
];

/// `_station_display_datas_2`.
static STATION_DISPLAY_DATAS_2: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [16, 5, 15],
        SPR_RAIL_PLATFORM_BUILDING_X | COLOUR,
    ),
    tile_seq_line([0, 11, 0], [16, 5, 2], SPR_RAIL_PLATFORM_X_FRONT | COLOUR),
];

/// `_station_display_datas_3`.
static STATION_DISPLAY_DATAS_3: [DrawTileSeqStruct; 2] = [
    tile_seq_line(
        [0, 0, 0],
        [5, 16, 15],
        SPR_RAIL_PLATFORM_BUILDING_Y | COLOUR,
    ),
    tile_seq_line([11, 0, 0], [5, 16, 2], SPR_RAIL_PLATFORM_Y_FRONT | COLOUR),
];

/// `_station_display_datas_4`.
static STATION_DISPLAY_DATAS_4: [DrawTileSeqStruct; 4] = [
    tile_seq_line(
        [0, 0, 0],
        [16, 5, 7],
        SPR_RAIL_PLATFORM_PILLARS_X_REAR | COLOUR,
    ),
    tile_seq_line([0, 11, 0], [16, 5, 2], SPR_RAIL_PLATFORM_X_FRONT | COLOUR),
    tile_seq_line(
        [0, 0, 16],
        [16, 16, 10],
        SPR_RAIL_ROOF_STRUCTURE_X_TILE_A | COLOUR,
    ),
    tile_seq_child(
        0,
        0,
        SPR_RAIL_ROOF_GLASS_X_TILE_A | TRANSPARENT,
        PALETTE_TO_TRANSPARENT,
    ),
];

/// `_station_display_datas_5`.
static STATION_DISPLAY_DATAS_5: [DrawTileSeqStruct; 4] = [
    tile_seq_line(
        [0, 0, 0],
        [5, 16, 2],
        SPR_RAIL_PLATFORM_PILLARS_Y_REAR | COLOUR,
    ),
    tile_seq_line([11, 0, 0], [5, 16, 2], SPR_RAIL_PLATFORM_Y_FRONT | COLOUR),
    tile_seq_line(
        [0, 0, 16],
        [16, 16, 10],
        SPR_RAIL_ROOF_STRUCTURE_Y_TILE_A | COLOUR,
    ),
    tile_seq_child(
        0,
        0,
        SPR_RAIL_ROOF_GLASS_Y_TILE_A | TRANSPARENT,
        PALETTE_TO_TRANSPARENT,
    ),
];

/// `_station_display_datas_6`.
static STATION_DISPLAY_DATAS_6: [DrawTileSeqStruct; 4] = [
    tile_seq_line([0, 0, 0], [16, 5, 2], SPR_RAIL_PLATFORM_X_REAR | COLOUR),
    tile_seq_line(
        [0, 11, 0],
        [16, 5, 2],
        SPR_RAIL_PLATFORM_PILLARS_X_FRONT | COLOUR,
    ),
    tile_seq_line(
        [0, 0, 16],
        [16, 16, 10],
        SPR_RAIL_ROOF_STRUCTURE_X_TILE_B | COLOUR,
    ),
    tile_seq_child(
        0,
        0,
        SPR_RAIL_ROOF_GLASS_X_TILE_B | TRANSPARENT,
        PALETTE_TO_TRANSPARENT,
    ),
];

/// `_station_display_datas_7`.
static STATION_DISPLAY_DATAS_7: [DrawTileSeqStruct; 4] = [
    tile_seq_line([0, 0, 0], [5, 16, 2], SPR_RAIL_PLATFORM_Y_REAR | COLOUR),
    tile_seq_line(
        [11, 0, 0],
        [5, 16, 2],
        SPR_RAIL_PLATFORM_PILLARS_Y_FRONT | COLOUR,
    ),
    tile_seq_line(
        [0, 0, 16],
        [16, 16, 10],
        SPR_RAIL_ROOF_STRUCTURE_Y_TILE_B | COLOUR,
    ),
    tile_seq_child(
        0,
        0,
        SPR_RAIL_ROOF_GLASS_Y_TILE_B | TRANSPARENT,
        PALETTE_TO_TRANSPARENT,
    ),
];

/// `_station_display_fence_nw`.
static STATION_DISPLAY_FENCE_NW: [DrawTileSeqStruct; 1] = [
    tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_X | COLOUR), // fences north
];

/// `_station_display_fence_ne`.
static STATION_DISPLAY_FENCE_NE: [DrawTileSeqStruct; 1] =
    [tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR)];

/// `_station_display_fence_sw`.
static STATION_DISPLAY_FENCE_SW: [DrawTileSeqStruct; 1] = [
    tile_seq_ground([15, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR), // fences west
];

/// `_station_display_fence_se`.
static STATION_DISPLAY_FENCE_SE: [DrawTileSeqStruct; 1] =
    [tile_seq_ground([0, 15, 0], SPR_AIRPORT_FENCE_X | COLOUR)];

/// `_station_display_terminal_a`.
static STATION_DISPLAY_TERMINAL_A: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [2, 0, 0],
    [11, 16, 40],
    SPR_AIRPORT_TERMINAL_A | COLOUR,
)];

/// `_station_display_tower_fence_sw`.
static STATION_DISPLAY_TOWER_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([3, 3, 0], [10, 10, 60], SPR_AIRPORT_TOWER | COLOUR),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_concourse`.
static STATION_DISPLAY_CONCOURSE: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 1, 0],
    [14, 14, 30],
    SPR_AIRPORT_CONCOURSE | COLOUR,
)];

/// `_station_display_datas_terminal_b`.
static STATION_DISPLAY_DATAS_TERMINAL_B: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [3, 3, 0],
    [10, 11, 35],
    SPR_AIRPORT_TERMINAL_B | COLOUR,
)];

/// `_station_display_datas_terminal_c`.
static STATION_DISPLAY_DATAS_TERMINAL_C: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 3, 0],
    [16, 11, 40],
    SPR_AIRPORT_TERMINAL_C | COLOUR,
)];

/// `_station_display_hangar_se`.
static STATION_DISPLAY_HANGAR_SE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([14, 0, 0], [2, 17, 28], SPR_AIRPORT_HANGAR_FRONT | COLOUR),
    tile_seq_line([0, 0, 0], [2, 17, 28], SPR_AIRPORT_HANGAR_REAR | COLOUR),
];

/// `_station_display_jetway_1`.
static STATION_DISPLAY_JETWAY_1: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 11, 0], [3, 3, 14], SPR_AIRPORT_JETWAY_1 | COLOUR),
    tile_seq_line([0, 0, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR),
];

/// `_station_display_jetway_2`.
static STATION_DISPLAY_JETWAY_2: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [2, 7, 0],
    [3, 3, 14],
    SPR_AIRPORT_JETWAY_2 | COLOUR,
)];

/// `_station_display_jetway_3`.
static STATION_DISPLAY_JETWAY_3: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [3, 2, 0],
    [3, 3, 14],
    SPR_AIRPORT_JETWAY_3 | COLOUR,
)];

/// `_station_display_passenger_tunnel`.
static STATION_DISPLAY_PASSENGER_TUNNEL: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 8, 0],
    [14, 3, 14],
    SPR_AIRPORT_PASSENGER_TUNNEL | COLOUR,
)];

/// `_station_display_radar_1_fence_sw`.
static STATION_DISPLAY_RADAR_1_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_1),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_2_fence_sw`.
static STATION_DISPLAY_RADAR_2_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_2),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_3_fence_sw`.
static STATION_DISPLAY_RADAR_3_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_3),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_4_fence_sw`.
static STATION_DISPLAY_RADAR_4_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_4),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_5_fence_sw`.
static STATION_DISPLAY_RADAR_5_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_5),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_6_fence_sw`.
static STATION_DISPLAY_RADAR_6_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_6),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_7_fence_sw`.
static STATION_DISPLAY_RADAR_7_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_7),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_8_fence_sw`.
static STATION_DISPLAY_RADAR_8_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_8),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_9_fence_sw`.
static STATION_DISPLAY_RADAR_9_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_9),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_10_fence_sw`.
static STATION_DISPLAY_RADAR_10_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_A),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_11_fence_sw`.
static STATION_DISPLAY_RADAR_11_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_B),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_12_fence_sw`.
static STATION_DISPLAY_RADAR_12_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_C),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_transmitter_fence_ne`.
static STATION_DISPLAY_TRANSMITTER_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 70], SPR_TRANSMITTER),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_datas_terminal_c_2`.
static STATION_DISPLAY_DATAS_TERMINAL_C_2: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 0, 0],
    [15, 15, 30],
    SPR_AIRFIELD_TERM_C_BUILD | COLOUR,
)];

/// `_station_display_flag_1_fence_ne`.
static STATION_DISPLAY_FLAG_1_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
    tile_seq_line([4, 11, 0], [1, 1, 20], SPR_AIRFIELD_WIND_1 | COLOUR),
];

/// `_station_display_flag_2_fence_ne`.
static STATION_DISPLAY_FLAG_2_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
    tile_seq_line([4, 11, 0], [1, 1, 20], SPR_AIRFIELD_WIND_2 | COLOUR),
];

/// `_station_display_flag_3_fence_ne`.
static STATION_DISPLAY_FLAG_3_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
    tile_seq_line([4, 11, 0], [1, 1, 20], SPR_AIRFIELD_WIND_3 | COLOUR),
];

/// `_station_display_flag_4_fence_ne`.
static STATION_DISPLAY_FLAG_4_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
    tile_seq_line([4, 11, 0], [1, 1, 20], SPR_AIRFIELD_WIND_4 | COLOUR),
];

/// `_station_display_small_depot_se`.
static STATION_DISPLAY_SMALL_DEPOT_SE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([14, 0, 0], [2, 17, 28], SPR_AIRFIELD_HANGAR_FRONT | COLOUR),
    tile_seq_line([0, 0, 0], [2, 17, 28], SPR_AIRFIELD_HANGAR_REAR | COLOUR),
];

/// `_station_display_heliport`.
static STATION_DISPLAY_HELIPORT: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 0, 0],
    [16, 16, 60],
    SPR_HELIPORT | COLOUR,
)];

/// `_station_display_datas_67`.
static STATION_DISPLAY_DATAS_67: [DrawTileSeqStruct; 3] = [
    tile_seq_line([0, 15, 0], [13, 1, 10], SPR_TRUCK_STOP_NE_BUILD_A | COLOUR),
    tile_seq_line([13, 0, 0], [3, 16, 10], SPR_TRUCK_STOP_NE_BUILD_B | COLOUR),
    tile_seq_line([2, 0, 0], [11, 1, 10], SPR_TRUCK_STOP_NE_BUILD_C | COLOUR),
];

/// `_station_display_datas_68`.
static STATION_DISPLAY_DATAS_68: [DrawTileSeqStruct; 3] = [
    tile_seq_line([15, 3, 0], [1, 13, 10], SPR_TRUCK_STOP_SE_BUILD_A | COLOUR),
    tile_seq_line([0, 0, 0], [16, 3, 10], SPR_TRUCK_STOP_SE_BUILD_B | COLOUR),
    tile_seq_line([0, 3, 0], [1, 11, 10], SPR_TRUCK_STOP_SE_BUILD_C | COLOUR),
];

/// `_station_display_datas_69`.
static STATION_DISPLAY_DATAS_69: [DrawTileSeqStruct; 3] = [
    tile_seq_line([3, 0, 0], [13, 1, 10], SPR_TRUCK_STOP_SW_BUILD_A | COLOUR),
    tile_seq_line([0, 0, 0], [3, 16, 10], SPR_TRUCK_STOP_SW_BUILD_B | COLOUR),
    tile_seq_line([3, 15, 0], [11, 1, 10], SPR_TRUCK_STOP_SW_BUILD_C | COLOUR),
];

/// `_station_display_datas_70`.
static STATION_DISPLAY_DATAS_70: [DrawTileSeqStruct; 3] = [
    tile_seq_line([0, 0, 0], [1, 13, 10], SPR_TRUCK_STOP_NW_BUILD_A | COLOUR),
    tile_seq_line([0, 13, 0], [16, 3, 10], SPR_TRUCK_STOP_NW_BUILD_B | COLOUR),
    tile_seq_line([15, 2, 0], [1, 11, 10], SPR_TRUCK_STOP_NW_BUILD_C | COLOUR),
];

/// `_station_display_datas_71`.
static STATION_DISPLAY_DATAS_71: [DrawTileSeqStruct; 3] = [
    tile_seq_line([2, 0, 0], [11, 1, 10], SPR_BUS_STOP_NE_BUILD_A | COLOUR),
    tile_seq_line([13, 0, 0], [3, 16, 10], SPR_BUS_STOP_NE_BUILD_B | COLOUR),
    tile_seq_line([0, 13, 0], [13, 3, 10], SPR_BUS_STOP_NE_BUILD_C | COLOUR),
];

/// `_station_display_datas_72`.
static STATION_DISPLAY_DATAS_72: [DrawTileSeqStruct; 3] = [
    tile_seq_line([0, 3, 0], [1, 11, 10], SPR_BUS_STOP_SE_BUILD_A | COLOUR),
    tile_seq_line([0, 0, 0], [16, 3, 10], SPR_BUS_STOP_SE_BUILD_B | COLOUR),
    tile_seq_line([13, 3, 0], [3, 13, 10], SPR_BUS_STOP_SE_BUILD_C | COLOUR),
];

/// `_station_display_datas_73`.
static STATION_DISPLAY_DATAS_73: [DrawTileSeqStruct; 3] = [
    tile_seq_line([3, 15, 0], [11, 1, 10], SPR_BUS_STOP_SW_BUILD_A | COLOUR),
    tile_seq_line([0, 0, 0], [3, 16, 10], SPR_BUS_STOP_SW_BUILD_B | COLOUR),
    tile_seq_line([3, 0, 0], [13, 3, 10], SPR_BUS_STOP_SW_BUILD_C | COLOUR),
];

/// `_station_display_datas_74`.
static STATION_DISPLAY_DATAS_74: [DrawTileSeqStruct; 3] = [
    tile_seq_line([15, 2, 0], [1, 11, 10], SPR_BUS_STOP_NW_BUILD_A | COLOUR),
    tile_seq_line([0, 13, 0], [16, 3, 10], SPR_BUS_STOP_NW_BUILD_B | COLOUR),
    tile_seq_line([0, 0, 0], [3, 13, 10], SPR_BUS_STOP_NW_BUILD_C | COLOUR),
];

/// `_station_display_datas_76`.
static STATION_DISPLAY_DATAS_76: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 4, 0],
    [16, 8, 8],
    SPR_DOCK_SLOPE_NE | COLOUR,
)];

/// `_station_display_datas_77`.
static STATION_DISPLAY_DATAS_77: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [4, 0, 0],
    [8, 16, 8],
    SPR_DOCK_SLOPE_SE | COLOUR,
)];

/// `_station_display_datas_78`.
static STATION_DISPLAY_DATAS_78: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 4, 0],
    [16, 8, 8],
    SPR_DOCK_SLOPE_SW | COLOUR,
)];

/// `_station_display_datas_79`.
static STATION_DISPLAY_DATAS_79: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [4, 0, 0],
    [8, 16, 8],
    SPR_DOCK_SLOPE_NW | COLOUR,
)];

/// `_station_display_datas_80`.
static STATION_DISPLAY_DATAS_80: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [0, 4, 0],
    [16, 8, 8],
    SPR_DOCK_FLAT_X | COLOUR,
)];

/// `_station_display_datas_81`.
static STATION_DISPLAY_DATAS_81: [DrawTileSeqStruct; 1] = [tile_seq_line(
    [4, 0, 0],
    [8, 16, 8],
    SPR_DOCK_FLAT_Y | COLOUR,
)];

/// `_station_display_datas_82`.
static STATION_DISPLAY_DATAS_82: [DrawTileSeqStruct; 1] =
    [tile_seq_line([4, -1, 0], [0, 0, 0], SPR_IMG_BUOY)];

/// `_station_display_tower`.
static STATION_DISPLAY_TOWER: [DrawTileSeqStruct; 1] = [
    tile_seq_line([3, 3, 0], [10, 10, 60], SPR_AIRPORT_TOWER | COLOUR), // control tower
];

/// `_station_display_radar_1_fence_ne`.
static STATION_DISPLAY_RADAR_1_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_1), // turning radar
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_2_fence_ne`.
static STATION_DISPLAY_RADAR_2_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_2),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_3_fence_ne`.
static STATION_DISPLAY_RADAR_3_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_3),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_4_fence_ne`.
static STATION_DISPLAY_RADAR_4_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_4),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_5_fence_ne`.
static STATION_DISPLAY_RADAR_5_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_5),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_6_fence_ne`.
static STATION_DISPLAY_RADAR_6_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_6),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_7_fence_ne`.
static STATION_DISPLAY_RADAR_7_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_7),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_8_fence_ne`.
static STATION_DISPLAY_RADAR_8_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_8),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_9_fence_ne`.
static STATION_DISPLAY_RADAR_9_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_9),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_10_fence_ne`.
static STATION_DISPLAY_RADAR_10_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_A),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_11_fence_ne`.
static STATION_DISPLAY_RADAR_11_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_B),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_radar_12_fence_ne`.
static STATION_DISPLAY_RADAR_12_FENCE_NE: [DrawTileSeqStruct; 2] = [
    tile_seq_line([7, 7, 0], [2, 2, 8], SPR_AIRPORT_RADAR_C),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_helipad_fence_sw`.
static STATION_DISPLAY_HELIPAD_FENCE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([10, 6, 0], [0, 0, 0], SPR_AIRPORT_HELIPAD),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR), // fences bottom
];

/// `_station_display_helipad_fence_nw`.
static STATION_DISPLAY_HELIPAD_FENCE_NW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([10, 6, 0], [0, 0, 0], SPR_AIRPORT_HELIPAD),
    tile_seq_line([0, 0, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR), // fences left
];

/// `_station_display_helipad`.
static STATION_DISPLAY_HELIPAD: [DrawTileSeqStruct; 1] =
    [tile_seq_line([10, 6, 0], [0, 0, 0], SPR_AIRPORT_HELIPAD)];

/// `_station_display_fence_ne_sw`.
static STATION_DISPLAY_FENCE_NE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR),
    tile_seq_ground([15, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR),
];

/// `_station_display_fence_nw_sw`.
static STATION_DISPLAY_FENCE_NW_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_X | COLOUR), // fences north
    tile_seq_ground([15, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR), // fences west
];

/// `_station_display_fence_se_sw`.
static STATION_DISPLAY_FENCE_SE_SW: [DrawTileSeqStruct; 2] = [
    tile_seq_ground([15, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR), // fences west
    tile_seq_ground([0, 15, 0], SPR_AIRPORT_FENCE_X | COLOUR), // fences south
];

/// `_station_display_fence_ne_nw`.
static STATION_DISPLAY_FENCE_NE_NW: [DrawTileSeqStruct; 2] = [
    tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_X | COLOUR), // fences north
    tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR), // fences east
];

/// `_station_display_fence_ne_se`.
static STATION_DISPLAY_FENCE_NE_SE: [DrawTileSeqStruct; 2] = [
    tile_seq_ground([0, 0, 0], SPR_AIRPORT_FENCE_Y | COLOUR), // fences east
    tile_seq_ground([0, 15, 0], SPR_AIRPORT_FENCE_X | COLOUR), // fences south
];

/// `_station_display_helipad_fence_NE_SE`.
static STATION_DISPLAY_HELIPAD_FENCE_NE_SE: [DrawTileSeqStruct; 3] = [
    tile_seq_line([10, 6, 0], [0, 0, 0], SPR_AIRPORT_HELIPAD),
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR), // fences east
    tile_seq_line([0, 15, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR), // fences south
];

/// `_station_display_low_building_fence_ne_nw`.
static STATION_DISPLAY_LOW_BUILDING_FENCE_NE_NW: [DrawTileSeqStruct; 3] = [
    tile_seq_line([0, 0, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR), // fences left
    tile_seq_line([0, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR), // fences east
    tile_seq_line(
        [3, 3, 0],
        [10, 10, 60],
        SPR_AIRPORT_HELIDEPOT_OFFICE | COLOUR,
    ), // helidepot office
];

/// `_station_display_low_building_fence_nw`.
static STATION_DISPLAY_LOW_BUILDING_FENCE_NW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR), // fences north
    tile_seq_line(
        [3, 3, 0],
        [10, 10, 60],
        SPR_AIRPORT_HELIDEPOT_OFFICE | COLOUR,
    ), // helidepot office
];

/// `_station_display_newhelipad_fence_se_sw`.
static STATION_DISPLAY_NEWHELIPAD_FENCE_SE_SW: [DrawTileSeqStruct; 3] = [
    tile_seq_line([0, 1, 2], [0, 0, 0], SPR_NEWHELIPAD),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR), // fences west
    tile_seq_line([0, 15, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR), // fences south
];

/// `_station_display_newhelipad_fence_nw_sw`.
static STATION_DISPLAY_NEWHELIPAD_FENCE_NW_SW: [DrawTileSeqStruct; 3] = [
    tile_seq_line([0, 1, 2], [0, 0, 0], SPR_NEWHELIPAD),
    tile_seq_line([15, 0, 0], [1, 16, 6], SPR_AIRPORT_FENCE_Y | COLOUR), // fences west
    tile_seq_line([0, 0, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR),  // fences north
];

/// `_station_display_newhelipad_fence_nw`.
static STATION_DISPLAY_NEWHELIPAD_FENCE_NW: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 1, 2], [0, 0, 0], SPR_NEWHELIPAD),
    tile_seq_line([0, 0, 0], [16, 1, 6], SPR_AIRPORT_FENCE_X | COLOUR), // fences north
];

/// `_station_display_low_building`.
static STATION_DISPLAY_LOW_BUILDING: [DrawTileSeqStruct; 1] = [
    tile_seq_line(
        [3, 3, 0],
        [10, 10, 60],
        SPR_AIRPORT_HELIDEPOT_OFFICE | COLOUR,
    ), // helidepot office
];

/// `_station_display_grass_west`.
static STATION_DISPLAY_GRASS_WEST: [DrawTileSeqStruct; 1] =
    [tile_seq_line([0, 0, 0], [0, 0, 0], SPR_GRASS_LEFT)];

/// `_station_display_grass_east`.
static STATION_DISPLAY_GRASS_EAST: [DrawTileSeqStruct; 1] =
    [tile_seq_line([0, 0, 0], [0, 0, 0], SPR_GRASS_RIGHT)];

/// `_station_display_datas_0168`.
static STATION_DISPLAY_DATAS_0168: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 3, 16], SPR_TRUCK_STOP_DT_X_W | COLOUR),
    tile_seq_line([0, 13, 0], [16, 3, 16], SPR_TRUCK_STOP_DT_X_E | COLOUR),
];

/// `_station_display_datas_0169`.
static STATION_DISPLAY_DATAS_0169: [DrawTileSeqStruct; 2] = [
    tile_seq_line([13, 0, 0], [3, 16, 16], SPR_TRUCK_STOP_DT_Y_W | COLOUR),
    tile_seq_line([0, 0, 0], [3, 16, 16], SPR_TRUCK_STOP_DT_Y_E | COLOUR),
];

/// `_station_display_datas_0170`.
static STATION_DISPLAY_DATAS_0170: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 3, 16], SPR_BUS_STOP_DT_X_W | COLOUR),
    tile_seq_line([0, 13, 0], [16, 3, 16], SPR_BUS_STOP_DT_X_E | COLOUR),
];

/// `_station_display_datas_0171`.
static STATION_DISPLAY_DATAS_0171: [DrawTileSeqStruct; 2] = [
    tile_seq_line([13, 0, 0], [3, 16, 16], SPR_BUS_STOP_DT_Y_W | COLOUR),
    tile_seq_line([0, 0, 0], [3, 16, 16], SPR_BUS_STOP_DT_Y_E | COLOUR),
];

/// `_station_display_datas_road_waypoint_X`.
static STATION_DISPLAY_DATAS_ROAD_WAYPOINT_X: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 3, 16], SPR_ROAD_WAYPOINT_X_W | COLOUR),
    tile_seq_line([0, 13, 0], [16, 3, 16], SPR_ROAD_WAYPOINT_X_E | COLOUR),
];

/// `_station_display_datas_road_waypoint_Y`.
static STATION_DISPLAY_DATAS_ROAD_WAYPOINT_Y: [DrawTileSeqStruct; 2] = [
    tile_seq_line([13, 0, 0], [3, 16, 16], SPR_ROAD_WAYPOINT_Y_W | COLOUR),
    tile_seq_line([0, 0, 0], [3, 16, 16], SPR_ROAD_WAYPOINT_Y_E | COLOUR),
];

/// `_station_display_datas_waypoint_X`.
static STATION_DISPLAY_DATAS_WAYPOINT_X: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [16, 5, 16], SPR_WAYPOINT_X_1 | COLOUR),
    tile_seq_line([0, 11, 0], [16, 5, 16], SPR_WAYPOINT_X_2 | COLOUR),
];

/// `_station_display_datas_waypoint_Y`.
static STATION_DISPLAY_DATAS_WAYPOINT_Y: [DrawTileSeqStruct; 2] = [
    tile_seq_line([0, 0, 0], [5, 16, 16], SPR_WAYPOINT_Y_1 | COLOUR),
    tile_seq_line([11, 0, 0], [5, 16, 16], SPR_WAYPOINT_Y_2 | COLOUR),
];

/// `_station_display_datas_rail`.
pub(crate) static STATION_DISPLAY_DATAS_RAIL: [DrawTileSprites; 8] = [
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_0),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_1),
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_2),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_3),
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_4),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_5),
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_6),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_7),
];

/// `_station_display_datas_airport`.
static STATION_DISPLAY_DATAS_AIRPORT: [DrawTileSprites; 74] = [
    DrawTileSprites::new(SPR_AIRPORT_APRON, &[]), // APT_APRON
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_NW), // APT_APRON_FENCE_NW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_SW), // APT_APRON_FENCE_SW
    DrawTileSprites::new(SPR_AIRPORT_AIRCRAFT_STAND, &[]), // APT_STAND
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_NS_WEST, &[]), // APT_APRON_W
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_EW_SOUTH, &[]), // APT_APRON_S
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_XING_SOUTH, &[]), // APT_APRON_VER_CROSSING_S
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_XING_WEST, &[]), // APT_APRON_HOR_CROSSING_W
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_NS_CTR, &[]), // APT_APRON_VER_CROSSING_N
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_XING_EAST, &[]), // APT_APRON_HOR_CROSSING_E
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_NS_EAST, &[]), // APT_APRON_E
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_EW_NORTH, &[]), // APT_ARPON_N
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_EW_CTR, &[]), // APT_APRON_HOR
    DrawTileSprites::new(SPR_AIRPORT_TAXIWAY_EW_NORTH, &STATION_DISPLAY_FENCE_SW), // APT_APRON_N_FENCE_SW
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_EXIT_A, &STATION_DISPLAY_FENCE_SE),    // APT_RUNWAY_1
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_EXIT_B, &STATION_DISPLAY_FENCE_SE),    // APT_RUNWAY_2
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_EXIT_C, &STATION_DISPLAY_FENCE_SE),    // APT_RUNWAY_3
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_EXIT_D, &STATION_DISPLAY_FENCE_SE),    // APT_RUNWAY_4
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &STATION_DISPLAY_FENCE_SE), // APT_RUNWAY_END_FENCE_SE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_TERMINAL_A),    // APT_BUILDING_2
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_TOWER_FENCE_SW), // APT_TOWER_FENCE_SW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_CONCOURSE), // APT_ROUND_TERMINAL
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_DATAS_TERMINAL_B), // APT_BUILDING_3
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_DATAS_TERMINAL_C), // APT_BUILDING_1
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_HANGAR_SE), // APT_DEPOT_SE
    DrawTileSprites::new(SPR_AIRPORT_AIRCRAFT_STAND, &STATION_DISPLAY_JETWAY_1), // APT_STAND_1
    DrawTileSprites::new(SPR_AIRPORT_AIRCRAFT_STAND, &STATION_DISPLAY_JETWAY_2), // APT_STAND_PIER_NE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_JETWAY_3),          // APT_PIER_NW_NE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_PASSENGER_TUNNEL),  // APT_PIER
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &[]),                              // APT_EMPTY
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_FENCE_NE), // APT_EMPTY_FENCE_NE
    TILE_SPRITE_NULL, // APT_RADAR_GRASS_FENCE_SW
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_TRANSMITTER_FENCE_NE), // APT_RADIO_TOWER_FENCE_NE
    DrawTileSprites::new(SPR_AIRFIELD_TERM_A, &[]), // APT_SMALL_BUILDING_3
    DrawTileSprites::new(SPR_AIRFIELD_TERM_B, &[]), // APT_SMALL_BUILDING_2
    DrawTileSprites::new(
        SPR_AIRFIELD_TERM_C_GROUND | COLOUR,
        &STATION_DISPLAY_DATAS_TERMINAL_C_2,
    ), // APT_SMALL_BUILDING_1
    DrawTileSprites::new(SPR_AIRFIELD_APRON_A, &STATION_DISPLAY_FENCE_SW), // APT_GRASS_FENCE_SW
    DrawTileSprites::new(SPR_AIRFIELD_APRON_B, &[]), // APT_GRASS_2
    DrawTileSprites::new(SPR_AIRFIELD_APRON_C, &[]), // APT_GRASS_1
    TILE_SPRITE_NULL,                               // APT_GRASS_FENCE_NE_FLAG
    DrawTileSprites::new(SPR_AIRFIELD_RUNWAY_NEAR_END, &STATION_DISPLAY_FENCE_SE), // APT_RUNWAY_SMALL_NEAR_END
    DrawTileSprites::new(SPR_AIRFIELD_RUNWAY_MIDDLE, &STATION_DISPLAY_FENCE_SE), // APT_RUNWAY_SMALL_MIDDLE
    DrawTileSprites::new(SPR_AIRFIELD_RUNWAY_FAR_END, &STATION_DISPLAY_FENCE_SE), // APT_RUNWAY_SMALL_FAR_END
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_SMALL_DEPOT_SE), // APT_SMALL_DEPOT_SE
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_HELIPORT),     // APT_HELIPORT
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &[]),                        // APT_RUNWAY_END
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_EXIT_B, &[]),                     // APT_RUNWAY_5
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_TOWER),          // APT_TOWER
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_NE),       // APT_APRON_FENCE_NE
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &STATION_DISPLAY_FENCE_NW), // APT_RUNWAY_END_FENCE_NW
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_EXIT_B, &STATION_DISPLAY_FENCE_NW), // APT_RUNWAY_FENCE_NW
    TILE_SPRITE_NULL, // APT_RADAR_FENCE_SW
    TILE_SPRITE_NULL, // APT_RADAR_FENCE_NE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_HELIPAD_FENCE_SW), // APT_HELIPAD_1
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_HELIPAD_FENCE_NW), // APT_HELIPAD_2_FENCE_NW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_HELIPAD),          // APT_HELIPAD_2
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_NE_SW), // APT_APRON_FENCE_NE_SW
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &STATION_DISPLAY_FENCE_NW_SW), // APT_RUNWAY_END_FENCE_NW_SW
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &STATION_DISPLAY_FENCE_SE_SW), // APT_RUNWAY_END_FENCE_SE_SW
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &STATION_DISPLAY_FENCE_NE_NW), // APT_RUNWAY_END_FENCE_NE_NW
    DrawTileSprites::new(SPR_AIRPORT_RUNWAY_END, &STATION_DISPLAY_FENCE_NE_SE), // APT_RUNWAY_END_FENCE_NE_SE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_HELIPAD_FENCE_NE_SE), // APT_HELIPAD_2_FENCE_NE_SE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_SE_SW), // APT_APRON_FENCE_SE_SW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_LOW_BUILDING_FENCE_NE_NW), // APT_LOW_BUILDING_FENCE_N
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_LOW_BUILDING_FENCE_NW), // APT_LOW_BUILDING_FENCE_NW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_SE), // APT_APRON_FENCE_SE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_NEWHELIPAD_FENCE_SE_SW), // APT_HELIPAD_3_FENCE_SE_SW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_NEWHELIPAD_FENCE_NW_SW), // APT_HELIPAD_3_FENCE_NW_SW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_NEWHELIPAD_FENCE_NW), // APT_HELIPAD_3_FENCE_NW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_LOW_BUILDING), // APT_LOW_BUILDING
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_FENCE_NE_SE),  // APT_APRON_FENCE_NE_SE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_GRASS_WEST),   // APT_APRON_HALF_EAST
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_GRASS_EAST),   // APT_APRON_HALF_WEST
    TILE_SPRITE_NULL, // APT_GRASS_FENCE_NE_FLAG_2
];

/// `_station_display_datas_airport_radar_grass_fence_sw`.
pub(crate) static STATION_DISPLAY_DATAS_AIRPORT_RADAR_GRASS_FENCE_SW: [DrawTileSprites; 12] = [
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_1_FENCE_SW), // APT_RADAR_GRASS_FENCE_SW
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_2_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_3_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_4_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_5_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_6_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_7_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_8_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_9_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_10_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_11_FENCE_SW),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_RADAR_12_FENCE_SW),
];

/// `_station_display_datas_airport_flag_grass_fence_ne`.
pub(crate) static STATION_DISPLAY_DATAS_AIRPORT_FLAG_GRASS_FENCE_NE: [DrawTileSprites; 4] = [
    DrawTileSprites::new(SPR_AIRFIELD_APRON_D, &STATION_DISPLAY_FLAG_1_FENCE_NE), // APT_GRASS_FENCE_NE_FLAG
    DrawTileSprites::new(SPR_AIRFIELD_APRON_D, &STATION_DISPLAY_FLAG_2_FENCE_NE),
    DrawTileSprites::new(SPR_AIRFIELD_APRON_D, &STATION_DISPLAY_FLAG_3_FENCE_NE),
    DrawTileSprites::new(SPR_AIRFIELD_APRON_D, &STATION_DISPLAY_FLAG_4_FENCE_NE),
];

/// `_station_display_datas_airport_radar_fence_sw`.
pub(crate) static STATION_DISPLAY_DATAS_AIRPORT_RADAR_FENCE_SW: [DrawTileSprites; 12] = [
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_1_FENCE_SW), // APT_RADAR_FENCE_SW
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_2_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_3_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_4_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_5_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_6_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_7_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_8_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_9_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_10_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_11_FENCE_SW),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_12_FENCE_SW),
];

/// `_station_display_datas_airport_radar_fence_ne`.
pub(crate) static STATION_DISPLAY_DATAS_AIRPORT_RADAR_FENCE_NE: [DrawTileSprites; 12] = [
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_1_FENCE_NE), // APT_RADAR_FENCE_NE
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_2_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_3_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_4_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_5_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_6_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_7_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_8_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_9_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_10_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_11_FENCE_NE),
    DrawTileSprites::new(SPR_AIRPORT_APRON, &STATION_DISPLAY_RADAR_12_FENCE_NE),
];

/// `_station_display_datas_airport_flag_grass_fence_ne_2`.
pub(crate) static STATION_DISPLAY_DATAS_AIRPORT_FLAG_GRASS_FENCE_NE_2: [DrawTileSprites; 4] = [
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_FLAG_1_FENCE_NE), // APT_GRASS_FENCE_NE_FLAG_2
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_FLAG_2_FENCE_NE),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_FLAG_3_FENCE_NE),
    DrawTileSprites::new(SPR_FLAT_GRASS_TILE, &STATION_DISPLAY_FLAG_4_FENCE_NE),
];

/// `_station_display_datas_truck`.
static STATION_DISPLAY_DATAS_TRUCK: [DrawTileSprites; 6] = [
    DrawTileSprites::new(SPR_TRUCK_STOP_NE_GROUND | COLOUR, &STATION_DISPLAY_DATAS_67),
    DrawTileSprites::new(SPR_TRUCK_STOP_SE_GROUND | COLOUR, &STATION_DISPLAY_DATAS_68),
    DrawTileSprites::new(SPR_TRUCK_STOP_SW_GROUND | COLOUR, &STATION_DISPLAY_DATAS_69),
    DrawTileSprites::new(SPR_TRUCK_STOP_NW_GROUND | COLOUR, &STATION_DISPLAY_DATAS_70),
    DrawTileSprites::new(SPR_ROAD_PAVED_STRAIGHT_X, &STATION_DISPLAY_DATAS_0168),
    DrawTileSprites::new(SPR_ROAD_PAVED_STRAIGHT_Y, &STATION_DISPLAY_DATAS_0169),
];

/// `_station_display_datas_bus`.
static STATION_DISPLAY_DATAS_BUS: [DrawTileSprites; 6] = [
    DrawTileSprites::new(SPR_BUS_STOP_NE_GROUND | COLOUR, &STATION_DISPLAY_DATAS_71),
    DrawTileSprites::new(SPR_BUS_STOP_SE_GROUND | COLOUR, &STATION_DISPLAY_DATAS_72),
    DrawTileSprites::new(SPR_BUS_STOP_SW_GROUND | COLOUR, &STATION_DISPLAY_DATAS_73),
    DrawTileSprites::new(SPR_BUS_STOP_NW_GROUND | COLOUR, &STATION_DISPLAY_DATAS_74),
    DrawTileSprites::new(SPR_ROAD_PAVED_STRAIGHT_X, &STATION_DISPLAY_DATAS_0170),
    DrawTileSprites::new(SPR_ROAD_PAVED_STRAIGHT_Y, &STATION_DISPLAY_DATAS_0171),
];

/// `_station_display_datas_road_waypoint`.
static STATION_DISPLAY_DATAS_ROAD_WAYPOINT: [DrawTileSprites; 6] = [
    TILE_SPRITE_NULL,
    TILE_SPRITE_NULL,
    TILE_SPRITE_NULL,
    TILE_SPRITE_NULL,
    DrawTileSprites::new(
        SPR_ROAD_PAVED_STRAIGHT_X,
        &STATION_DISPLAY_DATAS_ROAD_WAYPOINT_X,
    ),
    DrawTileSprites::new(
        SPR_ROAD_PAVED_STRAIGHT_Y,
        &STATION_DISPLAY_DATAS_ROAD_WAYPOINT_Y,
    ),
];

/// `_station_display_datas_oilrig`.
static STATION_DISPLAY_DATAS_OILRIG: [DrawTileSprites; 1] =
    [DrawTileSprites::new(SPR_FLAT_WATER_TILE, &[])];

/// `_station_display_datas_dock`.
static STATION_DISPLAY_DATAS_DOCK: [DrawTileSprites; 6] = [
    DrawTileSprites::new(
        SPR_SHORE_BASE + Slope::SLOPE_SW.to_underlying() as SpriteID,
        &STATION_DISPLAY_DATAS_76,
    ),
    DrawTileSprites::new(
        SPR_SHORE_BASE + Slope::SLOPE_NW.to_underlying() as SpriteID,
        &STATION_DISPLAY_DATAS_77,
    ),
    DrawTileSprites::new(
        SPR_SHORE_BASE + Slope::SLOPE_NE.to_underlying() as SpriteID,
        &STATION_DISPLAY_DATAS_78,
    ),
    DrawTileSprites::new(
        SPR_SHORE_BASE + Slope::SLOPE_SE.to_underlying() as SpriteID,
        &STATION_DISPLAY_DATAS_79,
    ),
    DrawTileSprites::new(SPR_FLAT_WATER_TILE, &STATION_DISPLAY_DATAS_80),
    DrawTileSprites::new(SPR_FLAT_WATER_TILE, &STATION_DISPLAY_DATAS_81),
];

/// `_station_display_datas_buoy`.
static STATION_DISPLAY_DATAS_BUOY: [DrawTileSprites; 1] = [DrawTileSprites::new(
    SPR_FLAT_WATER_TILE,
    &STATION_DISPLAY_DATAS_82,
)];

/// `_station_display_datas_waypoint`.
static STATION_DISPLAY_DATAS_WAYPOINT: [DrawTileSprites; 8] = [
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_WAYPOINT_X),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_WAYPOINT_Y),
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_WAYPOINT_X),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_WAYPOINT_Y),
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_WAYPOINT_X),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_WAYPOINT_Y),
    DrawTileSprites::new(SPR_RAIL_TRACK_X, &STATION_DISPLAY_DATAS_WAYPOINT_X),
    DrawTileSprites::new(SPR_RAIL_TRACK_Y, &STATION_DISPLAY_DATAS_WAYPOINT_Y),
];

/// `_station_bridgeable_info_rail`.
static STATION_BRIDGEABLE_INFO_RAIL: [BridgeableTileInfo; 8] = [
    allowed(2, &[F::EdgeSW, F::EdgeNE]), // X-axis empty platform.
    allowed(2, &[F::EdgeNW, F::EdgeSE]), // Y-axis empty platform.
    allowed(2, &[F::EdgeSW, F::EdgeNE]), // X-axis small building.
    allowed(2, &[F::EdgeNW, F::EdgeSE]), // Y-axis small building.
    allowed(
        5,
        &[F::EdgeSW, F::EdgeNE, F::EdgeSE, F::CornerE, F::CornerS],
    ), // X large building north.
    allowed(
        5,
        &[F::EdgeNW, F::EdgeSE, F::EdgeSW, F::CornerS, F::CornerW],
    ), // Y large building north.
    allowed(
        5,
        &[F::EdgeSW, F::EdgeNE, F::EdgeNW, F::CornerN, F::CornerW],
    ), // X large building south.
    allowed(
        5,
        &[F::EdgeNW, F::EdgeSE, F::EdgeNE, F::CornerN, F::CornerE],
    ), // Y large building south.
];

/// `_station_bridgeable_info_waypoint`.
static STATION_BRIDGEABLE_INFO_WAYPOINT: [BridgeableTileInfo; 2] = [
    allowed(2, &[F::EdgeSW, F::EdgeNE]), // X-axis waypoint.
    allowed(2, &[F::EdgeNW, F::EdgeSE]), // Y-axis waypoint.
];

/// `_station_bridgeable_info_dock`.
static STATION_BRIDGEABLE_INFO_DOCK: [BridgeableTileInfo; 6] = [
    allowed(2, &[]), // Northeast slope.
    allowed(2, &[]), // Southeast slope.
    allowed(2, &[]), // Southwest slope.
    allowed(2, &[]), // Northwest slope.
    allowed(3, &[]), // X-axis part on water.
    allowed(3, &[]), // Y-axis part on water.
];

/// `_station_bridgeable_info_buoy`.
static STATION_BRIDGEABLE_INFO_BUOY: [BridgeableTileInfo; 1] = [allowed(1, &[])];

/// `_station_bridgeable_info_roadstop`.
static STATION_BRIDGEABLE_INFO_ROADSTOP: [BridgeableTileInfo; 6] = [
    allowed(2, &[F::EdgeNE]),            // NE bay.
    allowed(2, &[F::EdgeSE]),            // SE bay.
    allowed(2, &[F::EdgeSW]),            // SW bay.
    allowed(2, &[F::EdgeNW]),            // NW bay.
    allowed(2, &[F::EdgeSW, F::EdgeNE]), // X-axis drive-through.
    allowed(2, &[F::EdgeNW, F::EdgeSE]), // Y-axis drive-through.
];

/// `_station_bridgeable_info_road_waypoint`.
static STATION_BRIDGEABLE_INFO_ROAD_WAYPOINT: [BridgeableTileInfo; 6] = [
    BridgeableTileInfo::DEFAULT,         // NE bay (unused)
    BridgeableTileInfo::DEFAULT,         // SE bay (unused)
    BridgeableTileInfo::DEFAULT,         // SW bay (unused)
    BridgeableTileInfo::DEFAULT,         // NW bay (unused)
    allowed(2, &[F::EdgeSW, F::EdgeNE]), // X-axis waypoint.
    allowed(2, &[F::EdgeNW, F::EdgeSE]), // Y-axis waypoint.
];

// Default waypoint is also drawn as fallback for `NewGRF` waypoints. As these are drawn/build like
// stations, they may use the same number of layouts.
const _: () = assert!(STATION_DISPLAY_DATAS_RAIL.len() == STATION_DISPLAY_DATAS_WAYPOINT.len());

/// `_station_display_datas`: the layouts of each `StationType`.
pub(crate) static STATION_DISPLAY_DATAS: [&[DrawTileSprites];
    StationType::End.to_underlying() as usize] = [
    &STATION_DISPLAY_DATAS_RAIL,
    &STATION_DISPLAY_DATAS_AIRPORT,
    &STATION_DISPLAY_DATAS_TRUCK,
    &STATION_DISPLAY_DATAS_BUS,
    &STATION_DISPLAY_DATAS_OILRIG,
    &STATION_DISPLAY_DATAS_DOCK,
    &STATION_DISPLAY_DATAS_BUOY,
    &STATION_DISPLAY_DATAS_WAYPOINT,
    &STATION_DISPLAY_DATAS_ROAD_WAYPOINT,
];

/// `_station_bridgeable_info`: the bridge information of each `StationType`.
pub(crate) static STATION_BRIDGEABLE_INFO: [&[BridgeableTileInfo];
    StationType::End.to_underlying() as usize] = [
    &STATION_BRIDGEABLE_INFO_RAIL,          // Rail
    &[],                                    // Airport
    &STATION_BRIDGEABLE_INFO_ROADSTOP,      // Truck
    &STATION_BRIDGEABLE_INFO_ROADSTOP,      // Bus
    &[],                                    // Oilrig
    &STATION_BRIDGEABLE_INFO_DOCK,          // Dock
    &STATION_BRIDGEABLE_INFO_BUOY,          // Buoy
    &STATION_BRIDGEABLE_INFO_WAYPOINT,      // RailWaypoint
    &STATION_BRIDGEABLE_INFO_ROAD_WAYPOINT, // RoadWaypoint
];
