/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/bridge_land.h`: the specifications of the original bridges. The sprite tables of
//! `bridge_land.h` stay with the C++ drawing.

use crate::bridge::{
    BridgeMiddlePillarFlags, BridgeSpec, ControlFlags, MAX_BRIDGES, MIDDLE_PIECES,
};
use crate::bridge_type::{BridgePillarFlag, BridgePillarFlags};
use crate::gfx_type::{PaletteID, SpriteID};
use crate::industrytype::NativeVec;
use crate::sprites::{
    PAL_NONE, PALETTE_TO_STRUCT_BROWN, PALETTE_TO_STRUCT_CONCRETE, PALETTE_TO_STRUCT_RED,
    PALETTE_TO_STRUCT_YELLOW,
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

/// The parameters of the macro `MBR`, in its order: the data that defines each bridge in the
/// game.
#[expect(clippy::upper_case_acronyms, reason = "the original macro's name")]
struct MBR {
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
const fn mbr(m: &MBR) -> BridgeSpec {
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

const BRIDGEPILLARFLAGS_ALL_CORNERS: BridgePillarFlags = BridgePillarFlags::EMPTY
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
    mbr(&MBR {
        y: 0,
        mnl: 0,
        mxl: u16::MAX,
        p: 80,
        mxs: 32,
        spr: 0xA24,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_WOODEN,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_WOODEN,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_WOODEN,
        pillars: ALL_PILLARS,
    }),
    mbr(&MBR {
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
    mbr(&MBR {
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
    mbr(&MBR {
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
    mbr(&MBR {
        y: 1930,
        mnl: 3,
        mxl: u16::MAX,
        p: 185,
        mxs: 96,
        spr: 0xA22,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_SUSPENSION_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_STEEL,
        pillars: SUSPENSION_PILLARS,
    }),
    mbr(&MBR {
        y: 1930,
        mnl: 3,
        mxl: u16::MAX,
        p: 192,
        mxs: 112,
        spr: 0xA22,
        plt: PALETTE_TO_STRUCT_YELLOW,
        dsc: STR_BRIDGE_NAME_SUSPENSION_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_SUSPENSION_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_SUSPENSION_STEEL,
        pillars: SUSPENSION_PILLARS,
    }),
    mbr(&MBR {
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
    mbr(&MBR {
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
    mbr(&MBR {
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
    mbr(&MBR {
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
    mbr(&MBR {
        y: 1995,
        mnl: 2,
        mxl: u16::MAX,
        p: 255,
        mxs: 320,
        spr: 0xA28,
        plt: PAL_NONE,
        dsc: STR_BRIDGE_NAME_TUBULAR_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_TUBULAR_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_TUBULAR_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&MBR {
        y: 2005,
        mnl: 2,
        mxl: u16::MAX,
        p: 380,
        mxs: 512,
        spr: 0xA28,
        plt: PALETTE_TO_STRUCT_YELLOW,
        dsc: STR_BRIDGE_NAME_TUBULAR_STEEL,
        nrl: STR_LAI_BRIDGE_DESCRIPTION_RAIL_TUBULAR_STEEL,
        nrd: STR_LAI_BRIDGE_DESCRIPTION_ROAD_TUBULAR_STEEL,
        pillars: CANTILEVER_PILLARS,
    }),
    mbr(&MBR {
        y: 2010,
        mnl: 2,
        mxl: u16::MAX,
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
