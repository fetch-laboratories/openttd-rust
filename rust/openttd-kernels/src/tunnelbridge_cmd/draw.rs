/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing tunnels and bridges (`tunnelbridge_cmd.cpp`): tunnel entrances, bridge heads and the
//! middle of a bridge, which the tile below it draws.

use crate::bitmath_func::has_bit;
use crate::bridge::{
    BridgeSpecRef, ControlFlag, get_bridge_foundation, get_bridge_spec, has_bridge_flat_ramp,
};
use crate::bridge_type::{BridgePieces, BridgePillarFlag, BridgePillarFlags, BridgeType};
use crate::clear_cmd::draw_clear_land_tile;
use crate::direction_func::{axis_to_diag_dir, diag_dir_to_axis, other_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::elrail::draw::{
    draw_rail_catenary, draw_rail_catenary_on_bridge, draw_rail_catenary_on_tunnel,
};
use crate::elrail::has_rail_catenary_drawn;
use crate::gfx_type::{PalSpriteID, SpriteID, SubSprite};
use crate::landscape::foundation::{draw_foundation, get_slope_pixel_z_on_edge};
use crate::map_func::World;
use crate::newgrf_commons::TileContext;
use crate::newgrf_railtype::get_custom_rail_sprite;
use crate::newgrf_roadtype::get_custom_road_sprite;
use crate::rail::{
    RailTrackBridgeOffset, RailTrackOffset, RailTypeInfoRef, RailTypeSpriteGroup,
    get_rail_type_info,
};
use crate::rail_cmd::draw::{is_reservation_shown, piece};
use crate::road::{RoadTypeInfoRef, RoadTypeSpriteGroup};
use crate::road_cmd::draw::{RoadAndTram, draw_road_overlays};
use crate::road_func::has_road_catenary_drawn;
use crate::road_type::RoadType;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::slope_func::slope_to_sprite_offset;
use crate::slope_type::Slope;
use crate::sprite::{Coord3D, SpriteBounds, TILE_HEIGHT_EXTENT, TILE_SIZE_EXTENT};
use crate::sprites::{
    PAL_NONE, PALETTE_CRASH, SPR_BRIDGE_DECKS_ROAD, SPR_EMPTY_BOUNDING_BOX,
    SPR_FLAT_SNOW_DESERT_TILE, SPR_RAILTYPE_TUNNEL_BASE, SPR_TRAMWAY_BASE, SPR_TRAMWAY_BRIDGE,
    SPR_TRAMWAY_OVERLAY, SPR_TRAMWAY_TUNNEL_WIRES, SPR_TUNNEL_ENTRY_REAR_ROAD, SPRITE_MASK,
};
use crate::table::bridge_land::{
    AQUEDUCT_SPRITE_TABLE_HEADS, AQUEDUCT_SPRITE_TABLE_MIDDLE, BRIDGE_SPRITE_TABLE,
    BRIDGEPILLARFLAGS_ALL_CORNERS,
};
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TILE_HEIGHT, TileIndex};
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::transport_type::TransportType;
use crate::tunnelbridge::get_tunnel_bridge_length;
use crate::viewport::sprites::{
    add_sortable_sprite_to_draw, draw_tile_ground, end_sprite_combine, start_sprite_combine,
};
use crate::viewport_type::{BB_HEIGHT_UNDER_BRIDGE, BB_Z_SEPARATOR};
use crate::water_cmd::draw::draw_shore_tile;
use crate::water_map::WaterClass;

/// `(int)TILE_HEIGHT`.
const HEIGHT: i32 = TILE_HEIGHT.cast_signed();
/// `TILE_SIZE`, in the extent of a box.
const SIZE: u8 = TILE_SIZE_EXTENT;

/// Z position of the bridge sprites relative to bridge height (downwards) (`BRIDGE_Z_START`).
const BRIDGE_Z_START: i8 = 3;

/// The box of a flat sprite of the whole tile.
static WHOLE_TILE: SpriteBounds = SpriteBounds::new([0; 3], [SIZE, SIZE, 0]);
/// The box of a sprite on the flat ramp of a bridge, one level above the tile.
static FLAT_RAMP: SpriteBounds =
    SpriteBounds::new([0, 0, TILE_HEIGHT_EXTENT.cast_signed()], [SIZE, SIZE, 0]);
/// The box of a sprite on a sloped ramp of a bridge, or of the ramp itself.
static SLOPED_RAMP: SpriteBounds = SpriteBounds::new([0; 3], [SIZE, SIZE, TILE_HEIGHT_EXTENT]);

/// The index of a direction in a table.
fn index(dir: DiagDirection) -> usize {
    usize::from(dir.to_underlying())
}

/// `sprite + dir`.
fn towards(sprite: SpriteID, dir: DiagDirection) -> SpriteID {
    sprite + SpriteID::from(dir.to_underlying())
}

/// Add an opaque sprite without a palette at a tile.
fn add_at_tile(sprite: SpriteID, ti: &TileInfo, bounds: &SpriteBounds) {
    add_sortable_sprite_to_draw(sprite, PAL_NONE, ti.position(), bounds, false, None);
}

/// `BridgeHasCustomSpriteTable` and `GetBridgeSpriteTable`: `N` sprites from `offset` on in the
/// sprite table for a rail/road bridge piece, and whether that is a custom table.
fn get_bridge_sprites<const N: usize>(
    bridge_type: BridgeType,
    piece: BridgePieces,
    offset: usize,
) -> ([PalSpriteID; N], bool) {
    native_assert!(piece < BridgePieces::NUM_BRIDGE_PIECES);
    if let Some(sprites) = get_bridge_spec(bridge_type).custom_sprites(piece, offset) {
        return (sprites, true);
    }
    let table = BRIDGE_SPRITE_TABLE[bridge_type as usize][usize::from(piece.to_underlying())];
    (sprites_of(table, offset), false)
}

/// `N` sprites from `offset` on in a table, whose rows are groups of four.
fn sprites_of<const N: usize>(table: &[[PalSpriteID; 4]], offset: usize) -> [PalSpriteID; N] {
    std::array::from_fn(|i| table.as_flattened()[offset + i])
}

/// `GetBridgeSpriteTableBaseOffset`: get the sprite table transport type base offset for a
/// rail/road bridge. `ramp` is the tile of the bridge ramp.
fn get_bridge_sprite_table_base_offset(
    world: &World<'_>,
    transport_type: TransportType,
    ramp: TileIndex,
) -> usize {
    match transport_type {
        TransportType::TRANSPORT_RAIL => get_rail_type_info(world.get_rail_type(ramp))
            .bridge_offset()
            .into(),
        TransportType::TRANSPORT_ROAD => 8,
        _ => not_reached(),
    }
}

/// `GetBridgeRampDirectionBaseOffset`: get bridge sprite table base offset for the ramp part of
/// bridge.
fn get_bridge_ramp_direction_base_offset(diagdir: DiagDirection) -> usize {
    // Bridge ramps are ordered SW, SE, NE, NW instead of NE, SE, SW, NW.
    [2, 1, 0, 3][index(diagdir)]
}

/// `GetBridgeMiddleAxisBaseOffset`: get bridge sprite table base offset for the middle part of
/// bridge.
fn get_bridge_middle_axis_base_offset(axis: Axis) -> usize {
    if axis == Axis::AXIS_X { 0 } else { 4 }
}

/// A pillar sprite, the northern corner of its box without its height, and the size of the box in
/// X and Y direction.
struct Pillar {
    /// Image and palette.
    psid: PalSpriteID,
    /// Pillar X.
    x: i32,
    /// Pillar Y.
    y: i32,
    /// Bounding box size in X direction.
    w: u8,
    /// Bounding box size in Y direction.
    h: u8,
}

impl Pillar {
    /// `DrawPillar`: draw a single pillar sprite. `subsprite` is for drawing halfpillars.
    fn draw(&self, z: i32, subsprite: Option<&'static SubSprite>) {
        /// Start offset of pillar wrt. bridge (downwards)
        const PILLAR_Z_OFFSET: i8 = TILE_HEIGHT_EXTENT.cast_signed() - BRIDGE_Z_START;
        let bounds = SpriteBounds::new(
            [0, 0, -PILLAR_Z_OFFSET],
            [self.w, self.h, BB_HEIGHT_UNDER_BRIDGE],
        )
        .with_offset([0, 0, PILLAR_Z_OFFSET]);
        let at = Coord3D {
            x: self.x,
            y: self.y,
            z,
        };
        let transparent = is_transparency_set(TransparencyOption::TO_BRIDGES);
        let PalSpriteID { sprite, pal } = self.psid;
        add_sortable_sprite_to_draw(sprite, pal, at, &bounds, transparent, subsprite);
    }

    /// `DrawPillarColumn`: draw the pillars from `z_top` down to `z_bottom`. Returns the reached Z
    /// at the bottom.
    fn draw_column(&self, z_bottom: i32, z_top: i32) -> i32 {
        let mut cur_z = z_top;
        while cur_z >= z_bottom {
            self.draw(cur_z, None);
            cur_z -= HEIGHT;
        }
        cur_z
    }

    /// Draw a column down to the higher of its two ground heights, north and south, and below it
    /// the half that reaches the lower one.
    fn draw_to_ground(&self, [z_north, z_south]: [i32; 2], z_top: i32, axis: Axis) {
        /// Big number compared to sprite size.
        const INF: i32 = 1000;
        const fn part(left: i32, right: i32) -> SubSprite {
            SubSprite {
                left,
                top: -INF,
                right,
                bottom: INF,
            }
        }
        static HALF_PILLAR_SUB_SPRITE: [[SubSprite; 2]; 2] = [
            [part(-14, INF), part(-INF, -15)], // X axis, north and south
            [part(-INF, 15), part(16, INF)],   // Y axis, north and south
        ];

        // Shared height of pillars
        let z = z_north.max(z_south);
        let bottom_z = self.draw_column(z, z_top);
        let [north, south] = &HALF_PILLAR_SUB_SPRITE[usize::from(axis.to_underlying())];
        if z_north < z {
            self.draw(bottom_z, Some(north));
        }
        if z_south < z {
            self.draw(bottom_z, Some(south));
        }
    }
}

/// `DrawBridgePillars`: draws the pillars under high bridges.
///
/// `psid` is the image and palette of a bridge pillar, `ti` the current bridge-middle-tile, `axis`
/// the orientation of the bridge and `drawfarpillar` whether to draw the pillar at the back. `x`
/// and `y` are the sprite position of the front pillar, and `z_bridge` the absolute height of the
/// bridge bottom.
fn draw_bridge_pillars(
    psid: PalSpriteID,
    ti: &TileInfo,
    axis: Axis,
    drawfarpillar: bool,
    [x, y]: [i32; 2],
    z_bridge: i32,
) {
    /// Bounding box size of pillars along bridge direction.
    static BOUNDING_BOX_SIZE: [u8; 2] = [16, 2];
    /// Sprite position offset of back facing pillar.
    static BACK_PILLAR_OFFSET: [i32; 2] = [0, 9];

    if psid.sprite == 0 {
        return;
    }

    // Determine ground height under pillars
    let south_dir = axis_to_diag_dir(axis);
    let (front_south, back_south) = get_slope_pixel_z_on_edge(ti.tileh, south_dir);
    let (front_north, back_north) =
        get_slope_pixel_z_on_edge(ti.tileh, reverse_diag_dir(south_dir));
    let front = [ti.z + front_north, ti.z + front_south];
    let back = [ti.z + back_north, ti.z + back_south];

    let along = usize::from(axis.to_underlying());
    let across = usize::from(other_axis(axis).to_underlying());
    let pillar = Pillar {
        psid,
        x,
        y,
        // x and y size of bounding-box of pillars
        w: BOUNDING_BOX_SIZE[along],
        h: BOUNDING_BOX_SIZE[across],
    };

    // Draw front pillars
    pillar.draw_to_ground(front, z_bridge, axis);

    // Draw back pillars, skip top two parts, which are hidden by the bridge
    let z_bridge_back = z_bridge - 2 * HEIGHT;
    if drawfarpillar && back.iter().any(|&z| z <= z_bridge_back) {
        // sprite position of back facing pillar
        let pillar = Pillar {
            x: x - BACK_PILLAR_OFFSET[along],
            y: y - BACK_PILLAR_OFFSET[across],
            ..pillar
        };
        pillar.draw_to_ground(back, z_bridge_back, axis);
    }
}

/// The type of road whose wires a tile draws, if any, from the road and the tram type of the tile
/// and their information. Road catenary takes precedence over tram.
fn wired_type([road_rt, tram_rt]: [RoadType; 2], types: RoadAndTram) -> Option<RoadTypeInfoRef> {
    types
        .road
        .filter(|_| has_road_catenary_drawn(road_rt))
        .or_else(|| types.tram.filter(|_| has_road_catenary_drawn(tram_rt)))
}

/// The context of the sprites of a bridge head, or of the middle of a bridge.
fn context(head: bool) -> TileContext {
    if head {
        TileContext::TCX_NORMAL
    } else {
        TileContext::TCX_ON_BRIDGE
    }
}

/// `GetBridgeRoadCatenary`: retrieve the sprites required for catenary on a road/tram bridge, the
/// back and the front one.
///
/// `rti` is the road or tram type to get catenary for, `head_tile` the bridge head tile with
/// roadtype information, `offset` the sprite offset identifying flat to sloped bridge tiles and
/// `head` whether we are drawing a bridge head.
fn get_bridge_road_catenary(
    rti: RoadTypeInfoRef,
    head_tile: TileIndex,
    offset: usize,
    head: bool,
) -> [SpriteID; 2] {
    /// `back_offsets`.
    static BACK_OFFSETS: [SpriteID; 6] = [95, 96, 99, 102, 100, 101];
    /// `front_offsets`.
    static FRONT_OFFSETS: [SpriteID; 6] = [97, 98, 103, 106, 104, 105];

    // Simplified from draw_road_type_catenary() to remove all the special cases required for
    // regular ground road
    let sprite = |rtsg| get_custom_road_sprite(rti, head_tile, rtsg, context(head), None);
    let back = sprite(RoadTypeSpriteGroup::ROTSG_CATENARY_BACK);
    let front = sprite(RoadTypeSpriteGroup::ROTSG_CATENARY_FRONT);
    if back == 0 && front == 0 {
        [
            SPR_TRAMWAY_BASE + BACK_OFFSETS[offset],
            SPR_TRAMWAY_BASE + FRONT_OFFSETS[offset],
        ]
    } else {
        [back, front].map(|spr| offset_unless_none(spr, 23 + sprite_offset(offset)))
    }
}

/// A sprite of a set, which stays 0 where there is no set.
fn offset_unless_none(set: SpriteID, offset: SpriteID) -> SpriteID {
    if set == 0 { 0 } else { set + offset }
}

/// The index of a flat or sloped bridge tile, one of six, as an offset between sprites.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's int offset, at most 5"
)]
fn sprite_offset(offset: usize) -> SpriteID {
    offset as SpriteID
}

/// The sprites that a bridge has for its roads, each 0 for none and with whether it is
/// transparent.
#[derive(Default)]
struct BridgeRoadSprites {
    /// `seq_back` and `trans_back`: the underlay, the road's and the tram's overlay and the back of
    /// the wires.
    back: [(SpriteID, bool); 4],
    /// `seq_front[0]` and `trans_front[0]`: the front of the wires.
    front: (SpriteID, bool),
}

/// Choose the sprites of the road and tram track on a bridge that is not invisible. The parameters
/// are those of [`draw_bridge_road_bits`].
fn get_bridge_road_sprites(
    head_tile: TileIndex,
    road_types: [RoadType; 2],
    offset: usize,
    head: bool,
    is_custom_layout: bool,
) -> BridgeRoadSprites {
    /// `overlay_offsets`.
    static OVERLAY_OFFSETS: [SpriteID; 6] = [0, 1, 11, 12, 13, 14];

    let sprite = |rti, rtsg| get_custom_road_sprite(rti, head_tile, rtsg, context(head), None);
    let is_bridge_transparent = || !head && is_transparency_set(TransparencyOption::TO_BRIDGES);
    let types = RoadAndTram::of_types(road_types);
    let bridge_offset = sprite_offset(offset);
    let mut sprites = BridgeRoadSprites::default();
    let [underlay, road_overlay, tram_overlay, wires] = &mut sprites.back;

    // Road underlay takes precedence over tram
    underlay.1 = is_bridge_transparent();
    if let Some(road_rti) = types.road {
        if road_rti.uses_overlay() {
            underlay.0 = sprite(road_rti, RoadTypeSpriteGroup::ROTSG_BRIDGE) + bridge_offset;
        } else if is_custom_layout {
            // For custom layouts draw a custom bridge deck.
            underlay.0 = SPR_BRIDGE_DECKS_ROAD + bridge_offset;
        }
    } else if let Some(tram_rti) = types.tram {
        underlay.0 = if tram_rti.uses_overlay() {
            sprite(tram_rti, RoadTypeSpriteGroup::ROTSG_BRIDGE)
        } else {
            SPR_TRAMWAY_BRIDGE
        } + bridge_offset;
    }

    // Draw road overlay
    road_overlay.1 = is_bridge_transparent();
    if let Some(road_rti) = types.road
        && road_rti.uses_overlay()
    {
        let overlay = sprite(road_rti, RoadTypeSpriteGroup::ROTSG_OVERLAY);
        road_overlay.0 = offset_unless_none(overlay, OVERLAY_OFFSETS[offset]);
    }

    // Draw tram overlay
    tram_overlay.1 = is_bridge_transparent();
    if let Some(tram_rti) = types.tram {
        if tram_rti.uses_overlay() {
            let overlay = sprite(tram_rti, RoadTypeSpriteGroup::ROTSG_OVERLAY);
            tram_overlay.0 = offset_unless_none(overlay, OVERLAY_OFFSETS[offset]);
        } else if types.road.is_some() {
            tram_overlay.0 = SPR_TRAMWAY_OVERLAY + OVERLAY_OFFSETS[offset];
        }
    }

    // Road catenary takes precedence over tram
    wires.1 = is_transparency_set(TransparencyOption::TO_CATENARY);
    sprites.front.1 = is_transparency_set(TransparencyOption::TO_CATENARY);
    if let Some(rti) = wired_type(road_types, types) {
        [wires.0, sprites.front.0] = get_bridge_road_catenary(rti, head_tile, offset, head);
    }
    sprites
}

/// `DrawBridgeRoadBits`: draws the road and trambits over an already drawn (lower end) of a bridge.
///
/// `head_tile` is the bridge head tile with roadtype information, `at` the place of the bridge and
/// `offset` the sprite offset identifying flat to sloped bridge tiles. `head` says whether we are
/// drawing a bridge head, and `is_custom_layout` whether the bridge uses a custom sprite layout.
fn draw_bridge_road_bits(
    world: &World<'_>,
    head_tile: TileIndex,
    at: Coord3D<i32>,
    offset: usize,
    head: bool,
    is_custom_layout: bool,
) {
    const BACK_X: SpriteBounds = SpriteBounds::new([0; 3], [0, SIZE, 40]);
    const BACK_Y: SpriteBounds = SpriteBounds::new([0; 3], [SIZE, 0, 40]);
    /// `back_bounds`.
    static BACK_BOUNDS: [SpriteBounds; 6] = [BACK_X, BACK_Y, BACK_Y, BACK_X, BACK_Y, BACK_X];
    const FRONT_X: SpriteBounds =
        SpriteBounds::new([15, 0, 0], [0, SIZE, 40]).with_offset([-15, 0, 0]);
    const FRONT_Y: SpriteBounds =
        SpriteBounds::new([0, 15, 0], [SIZE, 0, 40]).with_offset([0, -15, 0]);
    /// `front_bounds`.
    static FRONT_BOUNDS: [SpriteBounds; 6] = [FRONT_X, FRONT_Y, FRONT_Y, FRONT_X, FRONT_Y, FRONT_X];

    let road_types = [
        world.get_road_type_road(head_tile),
        world.get_road_type_tram(head_tile),
    ];

    let sprites = if head || !is_invisibility_set(TransparencyOption::TO_BRIDGES) {
        get_bridge_road_sprites(head_tile, road_types, offset, head, is_custom_layout)
    } else {
        BridgeRoadSprites::default()
    };
    let add = |(sprite, transparent), bounds| {
        if sprite != 0 {
            add_sortable_sprite_to_draw(sprite, PAL_NONE, at, bounds, transparent, None);
        }
    };

    // The sprites under the vehicles are drawn as SpriteCombine. start_sprite_combine() has already
    // been called
    // The bounding boxes here are the same as for bridge front/roof
    for sprite in sprites.back {
        add(sprite, &BACK_BOUNDS[offset]);
    }

    // Start a new SpriteCombine for the front part
    end_sprite_combine();
    start_sprite_combine();

    add(sprites.front, &FRONT_BOUNDS[offset]);
}

/// `DrawTile_TunnelBridge`: draws a tunnel of bridge tile. `ti` is a copy of `_cur_ti`.
///
/// For tunnels, this is rather simple, as you only need to draw the entrance.
/// Bridges are a bit more complex. The base offset is where the sprite selection comes into play
/// and it works a bit like a bitmask. For bridge heads:
/// - Bit 0: direction
/// - Bit 1: northern or southern heads
/// - Bit 2: Set if the bridge head is sloped
/// - Bit 3 and more: Railtype Specific subset
///
/// Please note that in this code, "roads" are treated as railtype 1, whilst the real railtypes are
/// 0, 2 and 3
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_tunnel_bridge(world: &World<'_>, ti: &mut TileInfo) {
    let transport_type = world.get_tunnel_bridge_transport_type(ti.tile);
    let tunnelbridge_direction = world.get_tunnel_bridge_direction(ti.tile);

    let blocked_pillars = if world.is_tunnel(ti.tile) {
        draw_tunnel(world, ti, transport_type, tunnelbridge_direction);

        BridgePillarFlags::EMPTY.set(match tunnelbridge_direction {
            DiagDirection::DIAGDIR_NE => BridgePillarFlag::EdgeNE,
            DiagDirection::DIAGDIR_SE => BridgePillarFlag::EdgeSE,
            DiagDirection::DIAGDIR_SW => BridgePillarFlag::EdgeSW,
            _ => BridgePillarFlag::EdgeNW,
        })
    } else {
        // is_bridge(ti.tile)
        draw_bridge_head(world, ti, transport_type, tunnelbridge_direction);

        if diag_dir_to_axis(tunnelbridge_direction) == Axis::AXIS_X {
            BridgePillarFlags::EMPTY
                .set(BridgePillarFlag::EdgeSW)
                .set(BridgePillarFlag::EdgeNE)
        } else {
            BridgePillarFlags::EMPTY
                .set(BridgePillarFlag::EdgeNW)
                .set(BridgePillarFlag::EdgeSE)
        }
    };
    draw_bridge_middle(world, ti, blocked_pillars);
}

/// Draw a tunnel entrance.
fn draw_tunnel(
    world: &World<'_>,
    ti: &TileInfo,
    transport_type: TransportType,
    tunnelbridge_direction: DiagDirection,
) {
    /* Front view of tunnel bounding boxes:
     *
     *   122223  <- BB_Z_SEPARATOR
     *   1    3
     *   1    3                1,3 = empty helper BB
     *   1    3                  2 = SpriteCombine of tunnel-roof and catenary (tram & elrail)
     *
     */
    const EDGE: i8 = SIZE.cast_signed() - 1;
    const ROOF_X: SpriteBounds = SpriteBounds::new([0, 1, BB_Z_SEPARATOR], [SIZE, SIZE - 1, 1]);
    const ROOF_Y: SpriteBounds = SpriteBounds::new([1, 0, BB_Z_SEPARATOR], [SIZE - 1, SIZE, 1]);
    /// Tunnel sprites are positioned at 15,15, but the bounding box covers most of the tile.
    static ROOF_BOUNDS: [SpriteBounds; 2] = [
        ROOF_X.with_offset([EDGE, EDGE - 1, -BB_Z_SEPARATOR]), // NE, SW
        ROOF_Y.with_offset([EDGE - 1, EDGE, -BB_Z_SEPARATOR]), // SE, NW
    ];
    /// Catenary sprites are positioned at 0,0, with the same bounding box as above.
    static CATENARY_BOUNDS: [SpriteBounds; 2] = [
        ROOF_X.with_offset([0, -1, -BB_Z_SEPARATOR]), // NE, SW
        ROOF_Y.with_offset([-1, 0, -BB_Z_SEPARATOR]), // SE, NW
    ];
    /// `rear_sep`.
    static REAR_SEP: [SpriteBounds; 2] = [
        SpriteBounds::new([0; 3], [SIZE, 1, TILE_HEIGHT_EXTENT]), // NE, SW
        SpriteBounds::new([0; 3], [1, SIZE, TILE_HEIGHT_EXTENT]), // SE, NW
    ];
    /// `front_sep`.
    static FRONT_SEP: [SpriteBounds; 2] = [
        SpriteBounds::new([0, EDGE, 0], [SIZE, 1, TILE_HEIGHT_EXTENT]), // NE, SW
        SpriteBounds::new([EDGE, 0, 0], [1, SIZE, TILE_HEIGHT_EXTENT]), // SE, NW
    ];
    let axis = diag_dir_to_axis(tunnelbridge_direction);
    let along = usize::from(axis.to_underlying());

    let mut image;
    let mut railtype_overlay = 0;
    if transport_type == TransportType::TRANSPORT_RAIL {
        let rti = get_rail_type_info(world.get_rail_type(ti.tile));
        image = rti.tunnel();
        if rti.uses_overlay() {
            // Check if the railtype has custom tunnel portals.
            railtype_overlay =
                tile_rail_sprite(rti, ti.tile, RailTypeSpriteGroup::RTSG_TUNNEL_PORTAL);
            if railtype_overlay != 0 {
                image = SPR_RAILTYPE_TUNNEL_BASE; // Draw blank grass tunnel base.
            }
        }
    } else {
        image = SPR_TUNNEL_ENTRY_REAR_ROAD;
    }

    if world.has_tunnel_bridge_snow_or_desert(ti.tile) {
        image += if railtype_overlay != 0 { 8 } else { 32 };
    }

    image += SpriteID::from(tunnelbridge_direction.to_underlying()) * 2;
    draw_tile_ground(image, PAL_NONE);

    let catenary = if transport_type == TransportType::TRANSPORT_ROAD {
        draw_tunnel_road(world, ti, tunnelbridge_direction, &CATENARY_BOUNDS[along])
    } else {
        draw_tunnel_rail(world, ti, tunnelbridge_direction)
    };

    if railtype_overlay != 0 && !catenary {
        start_sprite_combine();
    }

    add_at_tile(image + 1, ti, &ROOF_BOUNDS[along]);
    // Draw railtype tunnel portal overlay if defined.
    if railtype_overlay != 0 {
        let portal = towards(railtype_overlay, tunnelbridge_direction);
        add_at_tile(portal, ti, &ROOF_BOUNDS[along]);
    }

    if catenary || railtype_overlay != 0 {
        end_sprite_combine();
    }

    // Add helper BB for sprite sorting that separates the tunnel from things beside of it.
    add_at_tile(SPR_EMPTY_BOUNDING_BOX, ti, &REAR_SEP[along]);
    add_at_tile(SPR_EMPTY_BOUNDING_BOX, ti, &FRONT_SEP[along]);
}

/// Draw the road and tram track in a tunnel entrance. Returns whether it has started a
/// `SpriteCombine` with wires.
fn draw_tunnel_road(
    world: &World<'_>,
    ti: &TileInfo,
    tunnelbridge_direction: DiagDirection,
    catenary_bounds: &SpriteBounds,
) -> bool {
    let road_types = [
        world.get_road_type_road(ti.tile),
        world.get_road_type_tram(ti.tile),
    ];
    let types = RoadAndTram::of_types(road_types);
    let sprite = |rti, rtsg| get_custom_road_sprite(rti, ti.tile, rtsg, context(true), None);
    let sprite_offset = u32::from(diag_dir_to_axis(tunnelbridge_direction) == Axis::AXIS_X);
    let mut draw_underlay = true;

    // Road underlay takes precedence over tram
    let underlay_rti = types.road.unwrap_or_else(|| types.only_tram());
    if underlay_rti.uses_overlay() {
        let ground = sprite(underlay_rti, RoadTypeSpriteGroup::ROTSG_TUNNEL);
        if ground != 0 {
            draw_tile_ground(towards(ground, tunnelbridge_direction), PAL_NONE);
            draw_underlay = false;
        }
    }

    draw_road_overlays(ti.tile, PAL_NONE, types, [sprite_offset; 2], draw_underlay);

    let Some(rti) = wired_type(road_types, types) else {
        return false;
    };
    let mut catenary_sprite_base = sprite(rti, RoadTypeSpriteGroup::ROTSG_CATENARY_FRONT);
    if catenary_sprite_base == 0 {
        catenary_sprite_base = SPR_TRAMWAY_TUNNEL_WIRES;
    } else {
        catenary_sprite_base += 19;
    }

    start_sprite_combine();
    add_sortable_sprite_to_draw(
        towards(catenary_sprite_base, tunnelbridge_direction),
        PAL_NONE,
        ti.position(),
        catenary_bounds,
        is_transparency_set(TransparencyOption::TO_CATENARY),
        None,
    );
    true
}

/// `GetCustomRailSprite(rti, tile, rtsg)`, with the original's default context.
fn tile_rail_sprite(rti: RailTypeInfoRef, tile: TileIndex, rtsg: RailTypeSpriteGroup) -> SpriteID {
    get_custom_rail_sprite(rti, tile, rtsg, TileContext::TCX_NORMAL, None)
}

/// The straight track of an axis in an overlay set.
fn straight_overlay(overlay: SpriteID, axis: Axis) -> SpriteID {
    let track = if axis == Axis::AXIS_X {
        RailTrackOffset::RTO_X
    } else {
        RailTrackOffset::RTO_Y
    };
    piece(overlay, track)
}

/// The straight track of an axis without ground.
fn single_track(rti: RailTypeInfoRef, axis: Axis) -> SpriteID {
    if axis == Axis::AXIS_X {
        rti.single_x()
    } else {
        rti.single_y()
    }
}

/// Draw the track in a tunnel entrance. Returns whether it has started a `SpriteCombine` with
/// wires.
fn draw_tunnel_rail(
    world: &World<'_>,
    ti: &TileInfo,
    tunnelbridge_direction: DiagDirection,
) -> bool {
    let rail_type = world.get_rail_type(ti.tile);
    let rti = get_rail_type_info(rail_type);
    if rti.uses_overlay() {
        let surface = tile_rail_sprite(rti, ti.tile, RailTypeSpriteGroup::RTSG_TUNNEL);
        if surface != 0 {
            draw_tile_ground(towards(surface, tunnelbridge_direction), PAL_NONE);
        }
    }

    // PBS debugging, draw reserved tracks darker
    if is_reservation_shown() && world.has_tunnel_bridge_reservation(ti.tile) {
        let axis = diag_dir_to_axis(tunnelbridge_direction);
        let track = if rti.uses_overlay() {
            let overlay = tile_rail_sprite(rti, ti.tile, RailTypeSpriteGroup::RTSG_OVERLAY);
            straight_overlay(overlay, axis)
        } else {
            single_track(rti, axis)
        };
        draw_tile_ground(track, PALETTE_CRASH);
    }

    let catenary = has_rail_catenary_drawn(rail_type);
    if catenary {
        // Maybe draw pylons on the entry side
        draw_rail_catenary(world, ti);

        start_sprite_combine();
        // Draw wire above the ramp
        draw_rail_catenary_on_tunnel(world, ti);
    }
    catenary
}

/// Draw a bridge head.
fn draw_bridge_head(
    world: &World<'_>,
    ti: &mut TileInfo,
    transport_type: TransportType,
    tunnelbridge_direction: DiagDirection,
) {
    let axis = diag_dir_to_axis(tunnelbridge_direction);
    draw_foundation(world, ti, get_bridge_foundation(ti.tileh, axis));

    let mut base_offset = get_bridge_ramp_direction_base_offset(tunnelbridge_direction);
    // is_custom_layout is set if the rail/road bridge uses a custom layout.
    let ([psid], is_custom_layout) = if transport_type == TransportType::TRANSPORT_WATER {
        (sprites_of(&AQUEDUCT_SPRITE_TABLE_HEADS, base_offset), false)
    } else {
        let bridge_type = world.get_bridge_type(ti.tile);
        if ti.tileh == Slope::SLOPE_FLAT {
            base_offset += 4; // sloped bridge head
        }
        base_offset += get_bridge_sprite_table_base_offset(world, transport_type, ti.tile);
        get_bridge_sprites(bridge_type, BridgePieces::BRIDGE_PIECE_HEAD, base_offset)
    };

    if world.has_tunnel_bridge_snow_or_desert(ti.tile) {
        let snow = SPR_FLAT_SNOW_DESERT_TILE + slope_to_sprite_offset(ti.tileh);
        draw_tile_ground(snow, PAL_NONE);
    } else {
        let delta = world
            .dimensions
            .tile_offs_by_diag_dir(tunnelbridge_direction);
        let next = ti.tile + delta;
        if ti.tileh != Slope::SLOPE_FLAT
            && ti.z == 0
            && world.has_tile_water_class(next)
            && world.get_water_class(next) == WaterClass::Sea
        {
            draw_shore_tile(ti.tileh);
        } else {
            draw_clear_land_tile(ti.tileh, 3);
        }
    }

    // draw ramp

    // Draw Trambits and PBS Reservation as SpriteCombine
    let is_combined = transport_type == TransportType::TRANSPORT_ROAD
        || transport_type == TransportType::TRANSPORT_RAIL;
    if is_combined {
        start_sprite_combine();
    }

    // HACK set the height of the BB of a sloped ramp to 1 so a vehicle on
    // it doesn't disappear behind it
    // Bridge heads are drawn solid no matter how invisibility/transparency is set
    let bounds = if ti.tileh == Slope::SLOPE_FLAT {
        &WHOLE_TILE
    } else {
        &SLOPED_RAMP
    };
    let PalSpriteID { sprite, pal } = psid;
    add_sortable_sprite_to_draw(sprite, pal, ti.position(), bounds, false, None);

    if transport_type == TransportType::TRANSPORT_ROAD {
        let mut offset = index(tunnelbridge_direction);
        let mut at = ti.position();
        if ti.tileh == Slope::SLOPE_FLAT {
            offset += 2;
        } else {
            offset = (offset + 1) & 1;
            at.z += HEIGHT;
        }

        // draw_bridge_road_bits() calls end_sprite_combine() and start_sprite_combine()
        draw_bridge_road_bits(world, ti.tile, at, offset, true, is_custom_layout);

        end_sprite_combine();
    } else if transport_type == TransportType::TRANSPORT_RAIL {
        draw_bridge_head_rail(world, ti, tunnelbridge_direction, is_custom_layout);
    }
}

/// Draw the track on a bridge head, and end the `SpriteCombine` that its ramp began.
fn draw_bridge_head_rail(
    world: &World<'_>,
    ti: &TileInfo,
    tunnelbridge_direction: DiagDirection,
    is_custom_layout: bool,
) {
    let rail_type = world.get_rail_type(ti.tile);
    let rti = get_rail_type_info(rail_type);
    let axis = diag_dir_to_axis(tunnelbridge_direction);
    // The flat or the sloped sprite of a set, in its box.
    let add = |[flat, sloped]: [SpriteID; 2], pal| {
        let (sprite, bounds) = if has_bridge_flat_ramp(ti.tileh, axis) {
            (flat, &FLAT_RAMP)
        } else {
            (towards(sloped, tunnelbridge_direction), &SLOPED_RAMP)
        };
        add_sortable_sprite_to_draw(sprite, pal, ti.position(), bounds, false, None);
    };

    if is_custom_layout || rti.uses_overlay() {
        let surface = if rti.uses_overlay() {
            tile_rail_sprite(rti, ti.tile, RailTypeSpriteGroup::RTSG_BRIDGE)
        } else {
            rti.bridge_deck()
        };
        if surface != 0 {
            let flat = if axis == Axis::AXIS_X {
                RailTrackBridgeOffset::RTBO_X
            } else {
                RailTrackBridgeOffset::RTBO_Y
            };
            let sloped = RailTrackBridgeOffset::RTBO_SLOPE;
            let deck = [flat, sloped].map(|rtbo| surface + SpriteID::from(rtbo.to_underlying()));
            add(deck, PAL_NONE);
        }
    }

    // PBS debugging, draw reserved tracks darker
    if is_reservation_shown() && world.has_tunnel_bridge_reservation(ti.tile) {
        let track = if rti.uses_overlay() {
            let overlay = tile_rail_sprite(rti, ti.tile, RailTypeSpriteGroup::RTSG_OVERLAY);
            [
                straight_overlay(overlay, axis),
                piece(overlay, RailTrackOffset::RTO_SLOPE_NE),
            ]
        } else {
            [single_track(rti, axis), rti.single_sloped()]
        };
        add(track, PALETTE_CRASH);
    }

    end_sprite_combine();
    if has_rail_catenary_drawn(rail_type) {
        draw_rail_catenary(world, ti);
    }
}

/// `CalcBridgePiece`: compute bridge piece. Computes the bridge piece to display depending on the
/// position inside the bridge.
///
/// bridges pieces sequence (middle parts).
/// Note that it is not covering the bridge heads, which are always referenced by the same sprite
/// table.
/// - bridge len 1: `BRIDGE_PIECE_NORTH`
/// - bridge len 2: `BRIDGE_PIECE_NORTH` `BRIDGE_PIECE_SOUTH`
/// - bridge len 3: `BRIDGE_PIECE_NORTH` `BRIDGE_PIECE_MIDDLE_ODD` `BRIDGE_PIECE_SOUTH`
/// - bridge len 4: `BRIDGE_PIECE_NORTH` `BRIDGE_PIECE_INNER_NORTH` `BRIDGE_PIECE_INNER_SOUTH`
///   `BRIDGE_PIECE_SOUTH`
/// - bridge len 5: `BRIDGE_PIECE_NORTH` `BRIDGE_PIECE_INNER_NORTH` `BRIDGE_PIECE_MIDDLE_EVEN`
///   `BRIDGE_PIECE_INNER_SOUTH` `BRIDGE_PIECE_SOUTH`
/// - bridge len 6: `BRIDGE_PIECE_NORTH` `BRIDGE_PIECE_INNER_NORTH` `BRIDGE_PIECE_INNER_SOUTH`
///   `BRIDGE_PIECE_INNER_NORTH` `BRIDGE_PIECE_INNER_SOUTH` `BRIDGE_PIECE_SOUTH`
/// - bridge len 7: `BRIDGE_PIECE_NORTH` `BRIDGE_PIECE_INNER_NORTH` `BRIDGE_PIECE_INNER_SOUTH`
///   `BRIDGE_PIECE_MIDDLE_ODD` `BRIDGE_PIECE_INNER_NORTH` `BRIDGE_PIECE_INNER_SOUTH`
///   `BRIDGE_PIECE_SOUTH`
///
/// `#0` - always as first, `#1` - always as last (if len>1)
/// `#2`,`#3` are to pair in order
/// for odd bridges: `#5` is going in the bridge middle if on even position, `#4` on odd (counting
/// from 0)
///
/// `north` and `south` are the distances to the northernmost and southernmost tile of the bridge.
fn calc_bridge_piece(north: u32, south: u32) -> BridgePieces {
    let is_odd = |distance| distance & 1 != 0;
    if north == 1 {
        BridgePieces::BRIDGE_PIECE_NORTH
    } else if south == 1 {
        BridgePieces::BRIDGE_PIECE_SOUTH
    } else if north < south {
        if is_odd(north) {
            BridgePieces::BRIDGE_PIECE_INNER_SOUTH
        } else {
            BridgePieces::BRIDGE_PIECE_INNER_NORTH
        }
    } else if north > south {
        if is_odd(south) {
            BridgePieces::BRIDGE_PIECE_INNER_NORTH
        } else {
            BridgePieces::BRIDGE_PIECE_INNER_SOUTH
        }
    } else if is_odd(north) {
        BridgePieces::BRIDGE_PIECE_MIDDLE_EVEN
    } else {
        BridgePieces::BRIDGE_PIECE_MIDDLE_ODD
    }
}

/// `GetBridgeTilePillarFlags`: get pillar information for a bridge middle tile of a rail or road
/// bridge, from its type, its piece there and its axis.
fn get_bridge_tile_pillar_flags(
    spec: BridgeSpecRef,
    piece: BridgePieces,
    axis: Axis,
) -> BridgePillarFlags {
    if spec.ctrl_flags().test(ControlFlag::INVALID_PILLAR_FLAGS) {
        BRIDGEPILLARFLAGS_ALL_CORNERS
    } else {
        spec.pillar_flags(piece, axis)
    }
}

/// `DrawBridgeMiddle`: draw the middle bits of a bridge. `ti` is the tile to draw it on, and
/// `blocked_pillars` the pillar corners and edges blocked by the tile below the bridge.
pub(crate) fn draw_bridge_middle(
    world: &World<'_>,
    ti: &TileInfo,
    blocked_pillars: BridgePillarFlags,
) {
    /* Sectional view of bridge bounding boxes:
     *
     *  1           2                                1,2 = SpriteCombine of Bridge front/(back&floor) and RoadCatenary
     *  1           2                                  3 = empty helper BB
     *  1     7     2                                4,5 = pillars under higher bridges
     *  1 6 88888 6 2                                  6 = elrail-pylons
     *  1 6 88888 6 2                                  7 = elrail-wire
     *  1 6 88888 6 2  <- TILE_HEIGHT                  8 = rail-vehicle on bridge
     *  3333333333333  <- BB_Z_SEPARATOR
     *                 <- unused
     *    4       5    <- BB_HEIGHT_UNDER_BRIDGE
     *    4       5
     *    4       5
     *
     */

    if world.is_bridge_above(ti.tile) {
        draw_bridge_above(world, ti, blocked_pillars);
    }
}

/// The body of `DrawBridgeMiddle` for a tile below a bridge.
#[inline(never)] // Callgrind names it.
fn draw_bridge_above(world: &World<'_>, ti: &TileInfo, blocked_pillars: BridgePillarFlags) {
    const START: i8 = BRIDGE_Z_START;
    /// The floor and far part of a bridge, by axis.
    static FLOOR_BOUNDS: [SpriteBounds; 2] = [
        SpriteBounds::new([0, 0, START], [SIZE, 1, 40]).with_offset([0, 0, -START]),
        SpriteBounds::new([0, 0, START], [1, SIZE, 40]).with_offset([0, 0, -START]),
    ];
    /// The roof of a bridge, by axis.
    static ROOF_BOUNDS: [SpriteBounds; 2] = [
        SpriteBounds::new([0, 3, START], [SIZE, 1, 40]).with_offset([0, -3, -START]),
        SpriteBounds::new([3, 0, START], [1, SIZE, 40]).with_offset([-3, 0, -START]),
    ];
    static SEPARATOR: SpriteBounds = SpriteBounds::new([0; 3], [SIZE, SIZE, 1]);

    let rampnorth = world.get_northern_bridge_end(ti.tile);
    let rampsouth = world.get_southern_bridge_end(ti.tile);
    let transport_type = world.get_tunnel_bridge_transport_type(rampsouth);
    let axis = world.get_bridge_axis(ti.tile);
    let along = usize::from(axis.to_underlying());

    let mut base_offset = get_bridge_middle_axis_base_offset(axis);
    let is_aqueduct = transport_type == TransportType::TRANSPORT_WATER;
    // is_custom_layout is set if the rail/road bridge uses a custom layout.
    let ([floor, roof, pillar], is_custom_layout, drawfarpillar, pillars) = if is_aqueduct {
        let psid = sprites_of(&AQUEDUCT_SPRITE_TABLE_MIDDLE, base_offset);
        (psid, false, true, BRIDGEPILLARFLAGS_ALL_CORNERS)
    } else {
        let bridge_type = world.get_bridge_type(rampsouth);
        let bridge_piece = calc_bridge_piece(
            get_tunnel_bridge_length(world.dimensions, ti.tile, rampnorth) + 1,
            get_tunnel_bridge_length(world.dimensions, ti.tile, rampsouth) + 1,
        );
        let spec = get_bridge_spec(bridge_type);
        let drawfarpillar = !has_bit(spec.flags(), 0);
        base_offset += get_bridge_sprite_table_base_offset(world, transport_type, rampsouth);
        let (psid, is_custom_layout) = get_bridge_sprites(bridge_type, bridge_piece, base_offset);
        let pillars = get_bridge_tile_pillar_flags(spec, bridge_piece, axis);
        (psid, is_custom_layout, drawfarpillar, pillars)
    };

    let bridge_z = world.get_bridge_pixel_height(rampsouth);
    let mut at = Coord3D {
        x: ti.x,
        y: ti.y,
        z: bridge_z - i32::from(BRIDGE_Z_START),
    };
    let add_part = |PalSpriteID { sprite, pal }, at, bounds| {
        let transparent = is_transparency_set(TransparencyOption::TO_BRIDGES);
        add_sortable_sprite_to_draw(sprite, pal, at, bounds, transparent, None);
    };

    // Add a bounding box that separates the bridge from things below it.
    let below = Coord3D {
        z: bridge_z - HEIGHT + i32::from(BB_Z_SEPARATOR),
        ..at
    };
    add_sortable_sprite_to_draw(
        SPR_EMPTY_BOUNDING_BOX,
        PAL_NONE,
        below,
        &SEPARATOR,
        false,
        None,
    );

    // Draw Trambits as SpriteCombine
    if transport_type == TransportType::TRANSPORT_ROAD
        || transport_type == TransportType::TRANSPORT_RAIL
    {
        start_sprite_combine();
    }

    // Draw floor and far part of bridge
    if !is_invisibility_set(TransparencyOption::TO_BRIDGES) {
        add_part(floor, at, &FLOOR_BOUNDS[along]);
    }

    let on_bridge = Coord3D { z: bridge_z, ..at };
    if transport_type == TransportType::TRANSPORT_ROAD {
        // draw_bridge_road_bits() calls end_sprite_combine() and start_sprite_combine()
        let offset = along ^ 1;
        draw_bridge_road_bits(world, rampsouth, on_bridge, offset, false, is_custom_layout);
    } else if transport_type == TransportType::TRANSPORT_RAIL {
        let ramps = [rampnorth, rampsouth];
        draw_bridge_middle_rail(world, ramps, on_bridge, axis, is_custom_layout);

        if has_rail_catenary_drawn(world.get_rail_type(rampsouth)) {
            draw_rail_catenary_on_bridge(world, ti);
        }
    }

    // draw roof, the component of the bridge which is logically between the vehicle and the camera
    if !is_invisibility_set(TransparencyOption::TO_BRIDGES) {
        if axis == Axis::AXIS_X {
            at.y += 12;
        } else {
            at.x += 12;
        }
        if roof.sprite & SPRITE_MASK != 0 {
            add_part(roof, at, &ROOF_BOUNDS[along]);
        }
    }

    // Draw TramFront as SpriteCombine
    if transport_type == TransportType::TRANSPORT_ROAD {
        end_sprite_combine();
    }

    // Do not draw anything more if bridges are invisible
    if is_invisibility_set(TransparencyOption::TO_BRIDGES) {
        return;
    }

    if blocked_pillars.any(pillars) {
        return;
    }
    draw_bridge_pillars(pillar, ti, axis, drawfarpillar, [at.x, at.y], at.z);
}

/// Draw the track on the middle of a bridge, and end the `SpriteCombine` that its floor began. The
/// ramps are the northern and the southern one.
fn draw_bridge_middle_rail(
    world: &World<'_>,
    [rampnorth, rampsouth]: [TileIndex; 2],
    at: Coord3D<i32>,
    axis: Axis,
    is_custom_layout: bool,
) {
    let rti = get_rail_type_info(world.get_rail_type(rampsouth));
    let sprite =
        |ramp, rtsg| get_custom_rail_sprite(rti, ramp, rtsg, TileContext::TCX_ON_BRIDGE, None);
    let add = |sprite, pal| {
        let transparent = is_transparency_set(TransparencyOption::TO_BRIDGES);
        add_sortable_sprite_to_draw(sprite, pal, at, &WHOLE_TILE, transparent, None);
    };

    if (is_custom_layout || rti.uses_overlay())
        && !is_invisibility_set(TransparencyOption::TO_BRIDGES)
    {
        let surface = if rti.uses_overlay() {
            sprite(rampsouth, RailTypeSpriteGroup::RTSG_BRIDGE)
        } else {
            rti.bridge_deck()
        };
        if surface != 0 {
            add(surface + SpriteID::from(axis.to_underlying()), PAL_NONE);
        }
    }

    if is_reservation_shown()
        && !is_invisibility_set(TransparencyOption::TO_BRIDGES)
        && world.has_tunnel_bridge_reservation(rampnorth)
    {
        let track = if rti.uses_overlay() {
            let overlay = sprite(rampnorth, RailTypeSpriteGroup::RTSG_OVERLAY);
            straight_overlay(overlay, axis)
        } else {
            single_track(rti, axis)
        };
        add(track, PALETTE_CRASH);
    }

    end_sprite_combine();
}

/// `DrawBridgeMiddle`, for the C++ drawing.
///
/// # Safety
/// `ti` is the caller's tile. It may be `_cur_ti`, to which no reference is formed.
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_bridge_middle(ti: *const TileInfo, blocked_pillars: u8) {
    // SAFETY: This function's contract.
    let ti = unsafe { ti.read() };
    let blocked_pillars = BridgePillarFlags::from_base(blocked_pillars);
    draw_bridge_middle(&World::new(shared()), &ti, blocked_pillars);
}
