/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing road tiles (`road_cmd.cpp`): roads and tram tracks with their wires, lamps and trees,
//! level crossings and depots.
//!
//! A road type either has combined sprites of ground and road, or a `NewGRF` that overlays the road
//! on the ground ([`RoadTypeInfoRef::uses_overlay`]). A tram track without a `NewGRF` is always an
//! overlay, over the road or over the ground.

use crate::bitmath_func::has_at_most_one_bit;
use crate::bridge_type::{BridgePillarFlag, BridgePillarFlags};
use crate::company_func::{get_company_palette, local_company};
use crate::company_type::Owner;
use crate::direction_func::{axis_to_diag_dir, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::elrail::draw::draw_rail_catenary;
use crate::elrail::has_rail_catenary_drawn;
use crate::geometry_type::Point;
use crate::gfx_func::screen::{cur_dpi, gui_zoom};
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{Colours, PaletteID, SpriteID, SubSprite};
use crate::landscape::foundation::draw_foundation;
use crate::landscape::{get_partial_pixel_z, get_slope_pixel_z_in_corner};
use crate::landscape_type::LandscapeType;
use crate::map_func::World;
use crate::movement::{self, get_road_foundation};
use crate::newgrf::{self, GrfMiscBit, TramReplacement, has_grf_misc_bit};
use crate::newgrf_commons::TileContext;
use crate::newgrf_railtype::get_custom_rail_sprite;
use crate::newgrf_roadtype::get_custom_road_sprite;
use crate::openttd::{DisplayOptions, GameMode};
use crate::rail::{RailTypeInfoRef, RailTypeSpriteGroup, get_rail_type_info};
use crate::raw_field::read_field;
use crate::road::{
    RoadTypeFlag, RoadTypeInfo, RoadTypeInfoRef, RoadTypeSpriteGroup, get_road_tram_type,
    get_road_type_info, road_type_is_tram,
};
use crate::road_func::{
    axis_to_road_bits, diag_dir_to_road_bits, has_road_catenary, has_road_catenary_drawn,
};
use crate::road_map::{RoadTileType, Roadside};
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadTramType, RoadType};
use crate::services_assert::{not_reached, shared};
use crate::session::game_mode;
use crate::settings_type::{settings_client, settings_game};
use crate::slope_func::slope_to_sprite_offset;
use crate::slope_type::{Corner, Foundation, Slope};
use crate::sprite::{
    Coord3D, DrawTileSprites, SpriteBounds, TILE_HEIGHT_EXTENT, TILE_SIZE_EXTENT,
    draw_rail_tile_seq, draw_rail_tile_seq_in_gui, get_colour_palette,
};
use crate::sprites::{
    ONEWAY_SLOPE_N_OFFSET, ONEWAY_SLOPE_S_OFFSET, PAL_NONE, PALETTE_CRASH, PALETTE_TO_BARE_LAND,
    SPR_EXCAVATION_X, SPR_EXCAVATION_Y, SPR_FLAT_GRASS_TILE, SPR_FLAT_SNOW_DESERT_TILE,
    SPR_ONEWAY_BASE, SPR_ROAD_DEPOT, SPR_ROAD_Y, SPR_TRAMWAY_BACK_WIRES_SLOPED, SPR_TRAMWAY_BASE,
    SPR_TRAMWAY_DEPOT_NO_TRACK, SPR_TRAMWAY_DEPOT_WITH_TRACK, SPR_TRAMWAY_FRONT_WIRES_SLOPED,
    SPR_TRAMWAY_OVERLAY, SPR_TRAMWAY_TRAM,
};
use crate::station_map::is_any_road_stop;
use crate::table::road_land::{
    CROSSING_LAYOUT, CROSSING_LAYOUT_NE, CROSSING_LAYOUT_NW, CROSSING_LAYOUT_SE,
    CROSSING_LAYOUT_SW, ROAD_BACKPOLE_SPRITES_1, ROAD_DEPOT, ROAD_DISPLAY_TABLE,
    ROAD_FRONTWIRE_SPRITES_1,
};
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TileIndex, TileType};
use crate::transparency::{
    TransparencyOption, is_displayed, is_invisibility_set, is_transparency_set,
};
use crate::tunnelbridge_cmd::draw::draw_bridge_middle;
use crate::viewport::sprites::{
    add_sortable_sprite_to_draw, draw_ground_sprite_at, draw_tile_ground,
};
use crate::viewport_type::BB_HEIGHT_UNDER_BRIDGE;
use crate::zoom_type::ZoomLevel;

/// The type of the road and that of the tram track on a tile, or `None` for the original's null
/// pointer where there is none.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RoadAndTram {
    /// `road_rti`: road road type information.
    pub(crate) road: Option<RoadTypeInfoRef>,
    /// `tram_rti`: tram road type information.
    pub(crate) tram: Option<RoadTypeInfoRef>,
}

impl RoadAndTram {
    /// The types on a tile that may have a road.
    pub(crate) fn of_tile(world: &World<'_>, tile: TileIndex) -> Self {
        let road_rt = world.get_road_type_road(tile);
        let tram_rt = world.get_road_type_tram(tile);
        Self::of_types([road_rt, tram_rt])
    }

    /// The information of a road type and a tram type, each of which may be `INVALID_ROADTYPE`.
    pub(crate) fn of_types([road_rt, tram_rt]: [RoadType; 2]) -> Self {
        let info = |rt| (rt != RoadType::INVALID_ROADTYPE).then(|| get_road_type_info(rt));
        Self {
            road: info(road_rt),
            tram: info(tram_rt),
        }
    }

    /// The types of the C++ drawing, each null or an element of `_roadtypes`.
    fn from_pointers(road: *const RoadTypeInfo, tram: *const RoadTypeInfo) -> Self {
        let info =
            |rti: *const RoadTypeInfo| (!rti.is_null()).then(|| RoadTypeInfoRef(rti.cast_mut()));
        Self {
            road: info(road),
            tram: info(tram),
        }
    }

    /// The tram type of a tile without a road type, which the original reads without a test.
    pub(crate) fn only_tram(self) -> RoadTypeInfoRef {
        self.tram.expect("a tile of roads without any road type")
    }
}

/// `GetCustomRoadSprite`, with the original's defaults.
fn custom_sprite(rti: RoadTypeInfoRef, tile: TileIndex, rtsg: RoadTypeSpriteGroup) -> SpriteID {
    get_custom_road_sprite(rti, tile, rtsg, TileContext::TCX_NORMAL, None)
}

/// Whether some of the pieces are among `bits`.
fn has_any(pieces: RoadBits, bits: RoadBits) -> bool {
    pieces & bits != RoadBits::ROAD_NONE
}

/// `_road_sloped_sprites`: the sprite of sloped wires, from the slope of the tile less one.
static ROAD_SLOPED_SPRITES: [u8; 14] = [
    0, 0, 2, 0, //
    0, 1, 0, 0, //
    3, 0, 0, 0, //
    0, 0,
];

/// `GetRoadSpriteOffset`: get the sprite offset within a spritegroup.
fn get_road_sprite_offset(slope: Slope, bits: RoadBits) -> u32 {
    /// `offsets`.
    static OFFSETS: [u8; 16] = [
        0, 18, 17, 7, //
        16, 0, 10, 5, //
        15, 8, 1, 4, //
        9, 3, 6, 2,
    ];
    match slope {
        Slope::SLOPE_FLAT => OFFSETS[usize::from(bits.to_underlying())].into(),
        Slope::SLOPE_NE => 11,
        Slope::SLOPE_SE => 12,
        Slope::SLOPE_SW => 13,
        Slope::SLOPE_NW => 14,
        _ => not_reached(),
    }
}

/// `DrawRoadAsSnowOrDesert`: should the road be drawn as a unpaved snow/desert road?
/// By default, roads are always drawn as unpaved if they are on desert or above the snow line, but
/// `NewGRF`s can override this for desert.
fn draw_road_as_snow_or_desert(snow_or_desert: bool, roadside: Roadside) -> bool {
    snow_or_desert
        && !(settings_game().game_creation.landscape.get() == LandscapeType::Tropic
            && has_grf_misc_bit(GrfMiscBit::DesertPavedRoads)
            && roadside != Roadside::Barren
            && roadside != Roadside::Grass
            && roadside != Roadside::GrassRoadWorks)
}

/// The pieces of a junction that lead to neighbouring tiles which also have catenary, or all of
/// them if fewer than two do.
fn wired_pieces(world: &World<'_>, tile: TileIndex, rb: RoadBits) -> RoadBits {
    let has_catenary = |rt| rt != RoadType::INVALID_ROADTYPE && has_road_catenary(rt);
    let mut rb_new = RoadBits::ROAD_NONE;
    for dir in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        if has_any(rb, diag_dir_to_road_bits(dir)) {
            let neighbour = world.dimensions.tile_add_by_diag_dir(tile, dir);
            if world.may_have_road(neighbour) {
                let rt_road = world.get_road_type_road(neighbour);
                let rt_tram = world.get_road_type_tram(neighbour);

                if has_catenary(rt_road) || has_catenary(rt_tram) {
                    rb_new |= diag_dir_to_road_bits(dir);
                }
            }
        }
    }
    if rb_new.to_underlying().count_ones() >= 2 {
        rb_new
    } else {
        rb
    }
}

/// `DrawRoadTypeCatenary`: draws the catenary for the `RoadType` of the given tile. `rt` is the
/// road type to draw catenary for and `rb` the roadbits for the tram.
fn draw_road_type_catenary(world: &World<'_>, ti: &TileInfo, rt: RoadType, mut rb: RoadBits) {
    // Don't draw the catenary under a low bridge
    if world.is_bridge_above(ti.tile) && !is_transparency_set(TransparencyOption::TO_CATENARY) {
        let height = world.get_bridge_height(world.get_northern_bridge_end(ti.tile));

        if height <= world.tile_max_z(ti.tile) + 1 {
            return;
        }
    }

    if rb.to_underlying().count_ones() > 2 {
        // On junctions we check whether neighbouring tiles also have catenary, and possibly
        // do not draw catenary towards those neighbours, which do not have catenary.
        rb = wired_pieces(world, ti.tile, rb);
    }

    let rti = get_road_type_info(rt);
    let mut front = custom_sprite(rti, ti.tile, RoadTypeSpriteGroup::ROTSG_CATENARY_FRONT);
    let mut back = custom_sprite(rti, ti.tile, RoadTypeSpriteGroup::ROTSG_CATENARY_BACK);

    if front != 0 || back != 0 {
        if front != 0 {
            front += get_road_sprite_offset(ti.tileh, rb);
        }
        if back != 0 {
            back += get_road_sprite_offset(ti.tileh, rb);
        }
    } else if ti.tileh != Slope::SLOPE_FLAT {
        let slope = usize::from(ti.tileh.to_underlying()) - 1;
        back = SPR_TRAMWAY_BACK_WIRES_SLOPED + u32::from(ROAD_SLOPED_SPRITES[slope]);
        front = SPR_TRAMWAY_FRONT_WIRES_SLOPED + u32::from(ROAD_SLOPED_SPRITES[slope]);
    } else {
        back = SPR_TRAMWAY_BASE + ROAD_BACKPOLE_SPRITES_1[usize::from(rb.to_underlying())];
        front = SPR_TRAMWAY_BASE + ROAD_FRONTWIRE_SPRITES_1[usize::from(rb.to_underlying())];
    }

    // Catenary uses 1st company colour to help identify owner.
    // For tiles with OWNER_TOWN or OWNER_NONE, recolour CC to grey as a neutral colour.
    let owner = world.get_road_owner(ti.tile, get_road_tram_type(rt));
    let pal = if owner == Owner::OWNER_NONE || owner == Owner::OWNER_TOWN {
        get_colour_palette(Colours::COLOUR_GREY)
    } else {
        get_company_palette(owner)
    };
    draw_road_wires(ti, [back, front], pal);
}

/// Draw the pillars and wires of a road: the "back" and the "front" sprite, each of which may be 0
/// for none.
fn draw_road_wires(ti: &TileInfo, [back, front]: [SpriteID; 2], pal: PaletteID) {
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
    static WEST: SubSprite = part(-INF, -12);
    static NORTH: SubSprite = part(-12, 12);
    static EAST: SubSprite = part(12, INF);

    let draw = |sprite, bounds: &SpriteBounds, sub| {
        let transparent = is_transparency_set(TransparencyOption::TO_CATENARY);
        add_sortable_sprite_to_draw(sprite, pal, ti.position(), bounds, transparent, sub);
    };
    let mut z_wires = BB_HEIGHT_UNDER_BRIDGE;
    if ti.tileh != Slope::SLOPE_FLAT {
        z_wires += TILE_HEIGHT_EXTENT;
    }
    if back != 0 {
        // The "back" sprite contains the west, north and east pillars.
        // We cut the sprite at 3/8 of the west/east edges to create 3 sprites.
        // 3/8 is chosen so that sprites can somewhat graphically extend into the tile.
        for (corner, [x, y], sub) in [
            (Corner::CORNER_W, [15, 0], &WEST),
            (Corner::CORNER_N, [0, 0], &NORTH),
            (Corner::CORNER_E, [0, 15], &EAST),
        ] {
            let z = pillar_z(ti.tileh, corner);
            let bounds = SpriteBounds {
                origin: Coord3D { x, y, z },
                extent: Coord3D {
                    x: 1,
                    y: 1,
                    z: z_wires,
                },
                offset: Coord3D {
                    x: -x,
                    y: -y,
                    z: -z,
                },
            };
            draw(back, &bounds, Some(sub));
        }
    }
    if front != 0 {
        // Draw the "front" sprite (containing south pillar and wires) at a Z height that is both above the vehicles and above the "back" pillars.
        let z = z_wires.cast_signed();
        let bounds = SpriteBounds {
            origin: Coord3D { x: 0, y: 0, z },
            extent: Coord3D {
                x: TILE_SIZE_EXTENT,
                y: TILE_SIZE_EXTENT,
                z: 1,
            },
            offset: Coord3D { x: 0, y: 0, z: -z },
        };
        draw(front, &bounds, None);
    }
}

/// The height of a pillar at a corner.
#[expect(
    clippy::cast_possible_truncation,
    reason = "int8_t west_z = GetSlopePixelZInCorner(ti->tileh, CORNER_W)"
)]
fn pillar_z(tileh: Slope, corner: Corner) -> i8 {
    get_slope_pixel_z_in_corner(tileh, corner) as i8
}

/// `DrawRoadCatenary`: draws the catenary for the given tile.
pub(crate) fn draw_road_catenary(world: &World<'_>, ti: &TileInfo) {
    let mut road = RoadBits::ROAD_NONE;
    let mut tram = RoadBits::ROAD_NONE;

    let tile = ti.tile;
    match world.kind(tile) {
        TileType::MP_ROAD => {
            if world.is_normal_road(ti.tile) {
                road = world.get_road_bits(ti.tile, RoadTramType::RTT_ROAD);
                tram = world.get_road_bits(ti.tile, RoadTramType::RTT_TRAM);
            } else if world.is_level_crossing(ti.tile) {
                road = world.get_crossing_road_bits(ti.tile);
                tram = road;
            }
        }
        TileType::MP_STATION => {
            if world.asserted(move |m| is_any_road_stop(m, tile)) {
                road = if world.is_drive_through_stop_tile(ti.tile) {
                    axis_to_road_bits(world.get_drive_through_stop_axis(ti.tile))
                } else {
                    diag_dir_to_road_bits(world.get_bay_road_stop_dir(ti.tile))
                };
                tram = road;
            }
        }
        // No road here, no catenary to draw
        _ => return,
    }

    let rt = world.get_road_type_road(ti.tile);
    if rt != RoadType::INVALID_ROADTYPE && has_road_catenary_drawn(rt) {
        draw_road_type_catenary(world, ti, rt, road);
    }

    let rt = world.get_road_type_tram(ti.tile);
    if rt != RoadType::INVALID_ROADTYPE && has_road_catenary_drawn(rt) {
        draw_road_type_catenary(world, ti, rt, tram);
    }
}

/// `DrawRoadDetail`: draws details on/around the road. `img` is the sprite to draw, `dx` and `dy`
/// the offset from the top of the BB of the tile, `h` the height of the sprite to draw and
/// `transparent` whether the sprite should be transparent (used for roadside trees).
fn draw_road_detail(
    world: &World<'_>,
    img: SpriteID,
    ti: &TileInfo,
    [dx, dy]: [i8; 2],
    h: u8,
    transparent: bool,
) {
    let mut at = ti.position();
    if ti.tileh != Slope::SLOPE_FLAT {
        let (x, y) = (ti.x | i32::from(dx), ti.y | i32::from(dy));
        at.z = movement::table(world.shared).get_slope_pixel_z_in(world, x, y, false);
    }
    let bounds = SpriteBounds::new([dx, dy, 0], [2, 2, h]);
    add_sortable_sprite_to_draw(img, PAL_NONE, at, &bounds, transparent, None);
}

/// `DrawRoadOverlays`: draw road underlay and overlay sprites. `road_offset` is the road sprite
/// offset and `tram_offset` the tram sprite offset (both based on road bits), and `draw_underlay`
/// says whether to draw underlays.
pub(crate) fn draw_road_overlays(
    tile: TileIndex,
    pal: PaletteID,
    types: RoadAndTram,
    [road_offset, tram_offset]: [u32; 2],
    draw_underlay: bool,
) {
    if draw_underlay {
        // Road underlay takes precedence over tram
        if let Some(road_rti) = types.road {
            if road_rti.uses_overlay() {
                let ground = custom_sprite(road_rti, tile, RoadTypeSpriteGroup::ROTSG_GROUND);
                draw_tile_ground(ground + road_offset, pal);
            }
        } else {
            let tram_rti = types.only_tram();
            if tram_rti.uses_overlay() {
                let ground = custom_sprite(tram_rti, tile, RoadTypeSpriteGroup::ROTSG_GROUND);
                draw_tile_ground(ground + tram_offset, pal);
            } else {
                draw_tile_ground(SPR_TRAMWAY_TRAM + tram_offset, pal);
            }
        }
    }

    // Draw road overlay
    if let Some(road_rti) = types.road
        && road_rti.uses_overlay()
    {
        let ground = custom_sprite(road_rti, tile, RoadTypeSpriteGroup::ROTSG_OVERLAY);
        if ground != 0 {
            draw_tile_ground(ground + road_offset, pal);
        }
    }

    // Draw tram overlay
    if let Some(tram_rti) = types.tram {
        if tram_rti.uses_overlay() {
            let ground = custom_sprite(tram_rti, tile, RoadTypeSpriteGroup::ROTSG_OVERLAY);
            if ground != 0 {
                draw_tile_ground(ground + tram_offset, pal);
            }
        } else if types.road.is_some() {
            draw_tile_ground(SPR_TRAMWAY_OVERLAY + tram_offset, pal);
        }
    }
}

/// `GetRoadGroundSprite`: get ground sprite to draw for a road tile, and its palette. `rti` is the
/// road type info, `offset` the road sprite offset and `snow_or_desert` whether to get snow/desert
/// ground sprite.
fn get_road_ground_sprite(
    tileh: Slope,
    roadside: Roadside,
    rti: Option<RoadTypeInfoRef>,
    offset: u32,
    snow_or_desert: bool,
) -> (SpriteID, PaletteID) {
    let as_snow_or_desert = draw_road_as_snow_or_desert(snow_or_desert, roadside);

    // Draw bare ground sprite if no road or road uses overlay system.
    if rti.is_none_or(RoadTypeInfoRef::uses_overlay) {
        if as_snow_or_desert {
            let image = SPR_FLAT_SNOW_DESERT_TILE + slope_to_sprite_offset(tileh);
            return (image, PAL_NONE);
        }

        let grass = SPR_FLAT_GRASS_TILE + slope_to_sprite_offset(tileh);
        match roadside {
            Roadside::Barren => return (grass, PALETTE_TO_BARE_LAND),
            Roadside::Grass | Roadside::GrassRoadWorks => return (grass, PAL_NONE),
            _ => {} // Paved
        }
    }

    // Draw original road base sprite
    let image = SPR_ROAD_Y + offset;
    if as_snow_or_desert {
        return (image + 19, PAL_NONE);
    }
    match roadside {
        Roadside::Barren => (image, PALETTE_TO_BARE_LAND),
        Roadside::Grass | Roadside::GrassRoadWorks => (image, PAL_NONE),
        _ => (image - 19, PAL_NONE), // Paved
    }
}

/// `DrawRoadGroundSprites`: draw road ground sprites. `road` and `tram` are their bits and `types`
/// their road type information, and `snow_or_desert` says whether to draw snow/desert ground
/// sprites.
pub(crate) fn draw_road_ground_sprites(
    tile: TileIndex,
    tileh: Slope,
    [road, tram]: [RoadBits; 2],
    types: RoadAndTram,
    roadside: Roadside,
    snow_or_desert: bool,
) {
    // Determine sprite offsets
    let road_offset = get_road_sprite_offset(tileh, road);
    let tram_offset = get_road_sprite_offset(tileh, tram);

    // Draw baseset underlay
    let offset = if road == RoadBits::ROAD_NONE {
        tram_offset
    } else {
        road_offset
    };
    let (image, pal) = get_road_ground_sprite(tileh, roadside, types.road, offset, snow_or_desert);
    draw_tile_ground(image, pal);

    draw_road_overlays(tile, pal, types, [road_offset, tram_offset], true);
}

/// Draw one way: the arrows of a road of type `road_rti` with the bits `road`.
fn draw_one_way(world: &World<'_>, ti: &TileInfo, road_rti: RoadTypeInfoRef, road: RoadBits) {
    let drd = world.get_disallowed_road_directions(ti.tile);
    if drd == DisallowedRoadDirections::DRD_NONE {
        return;
    }
    let mut oneway = custom_sprite(road_rti, ti.tile, RoadTypeSpriteGroup::ROTSG_ONEWAY);

    if oneway == 0 {
        oneway = SPR_ONEWAY_BASE;
    }

    match ti.tileh {
        Slope::SLOPE_NE | Slope::SLOPE_NW => oneway += SpriteID::from(ONEWAY_SLOPE_N_OFFSET),
        Slope::SLOPE_SE | Slope::SLOPE_SW => oneway += SpriteID::from(ONEWAY_SLOPE_S_OFFSET),
        _ => {}
    }

    oneway += u32::from(drd.to_underlying()) - 1;
    if road != RoadBits::ROAD_X {
        oneway += 3;
    }
    let at = Coord3D {
        x: 8,
        y: 8,
        z: get_partial_pixel_z(8, 8, ti.tileh).cast_signed(),
    };
    draw_ground_sprite_at(oneway, PAL_NONE, at, None, Point::default());
}

/// `DrawRoadBits`: draw ground sprite and road pieces.
fn draw_road_bits(world: &World<'_>, ti: &mut TileInfo) {
    let road = world.get_road_bits(ti.tile, RoadTramType::RTT_ROAD);
    let tram = world.get_road_bits(ti.tile, RoadTramType::RTT_TRAM);

    let types = RoadAndTram::of_tile(world, ti.tile);

    if ti.tileh != Slope::SLOPE_FLAT {
        // draw_foundation() modifies ti.
        draw_foundation(world, ti, get_road_foundation(ti.tileh, road | tram));
    }

    let roadside = world.get_roadside(ti.tile);
    let snow_or_desert = world.is_on_snow_or_desert(ti.tile);
    draw_road_ground_sprites(
        ti.tile,
        ti.tileh,
        [road, tram],
        types,
        roadside,
        snow_or_desert,
    );

    // Draw one way
    if let Some(road_rti) = types.road {
        draw_one_way(world, ti, road_rti, road);
    }

    if world.has_road_works(ti.tile) {
        // Road works
        let image = if has_any(road | tram, RoadBits::ROAD_X) {
            SPR_EXCAVATION_X
        } else {
            SPR_EXCAVATION_Y
        };
        draw_tile_ground(image, PAL_NONE);
        return;
    }

    // Draw road, tram catenary
    draw_road_catenary(world, ti);

    // Return if full detail is disabled, or we are zoomed fully out.
    if !is_displayed(DisplayOptions::DO_FULL_DETAIL) || cur_dpi().zoom > ZoomLevel::Detail {
        return;
    }

    draw_road_details(world, ti, [road, tram]);
}

/// The street lights and trees of a road.
fn draw_road_details(world: &World<'_>, ti: &TileInfo, [road, tram]: [RoadBits; 2]) {
    let roadside = world.get_roadside(ti.tile);
    // What hides the details, or none if the roadside has none.
    let to = match roadside {
        Roadside::Trees => Some(TransparencyOption::TO_TREES),
        Roadside::StreetLights => Some(TransparencyOption::TO_HOUSES),
        _ => None,
    };

    // Do not draw details (street lights, trees) under low bridge
    if world.is_bridge_above(ti.tile) && to.is_some() {
        let height = world.get_bridge_height(world.get_northern_bridge_end(ti.tile));
        let mut minz = world.tile_max_z(ti.tile) + 2;

        if roadside == Roadside::Trees {
            minz += 1;
        }

        if height < minz {
            return;
        }
    }

    // If there are no road bits, return, as there is nothing left to do
    if has_at_most_one_bit(road.to_underlying().into()) {
        return;
    }

    // Do not draw details when invisible.
    if to.is_some_and(is_invisibility_set) {
        return;
    }

    // Check whether details should be transparent.
    let is_transparent = to.is_some_and(is_transparency_set);

    // Draw extra details.
    let table = ROAD_DISPLAY_TABLE[usize::from(roadside.to_underlying())];
    for drts in table[usize::from((road | tram).to_underlying())] {
        let place = [drts.subcoord_x.cast_signed(), drts.subcoord_y.cast_signed()];
        draw_road_detail(world, drts.image.into(), ti, place, 0x10, is_transparent);
    }
}

/// `DrawTile_Road`: tile callback function for rendering a road tile to the screen. `ti` is a copy
/// of `_cur_ti`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_road(world: &World<'_>, ti: &mut TileInfo) {
    let mut blocked_pillars = BridgePillarFlags::EMPTY;
    match world.get_road_tile_type(ti.tile) {
        RoadTileType::Normal => {
            draw_road_bits(world, ti);

            if world.is_bridge_above(ti.tile) {
                let bits = world.get_all_road_bits(ti.tile);
                for (piece, edge) in [
                    (RoadBits::ROAD_NE, BridgePillarFlag::EdgeNE),
                    (RoadBits::ROAD_SE, BridgePillarFlag::EdgeSE),
                    (RoadBits::ROAD_SW, BridgePillarFlag::EdgeSW),
                    (RoadBits::ROAD_NW, BridgePillarFlag::EdgeNW),
                ] {
                    if has_any(bits, piece) {
                        blocked_pillars = blocked_pillars.set(edge);
                    }
                }
            }
        }

        RoadTileType::Crossing => {
            draw_level_crossing(world, ti);
            blocked_pillars = BridgePillarFlags::EMPTY
                .set(BridgePillarFlag::EdgeSW)
                .set(BridgePillarFlag::EdgeNE)
                .set(BridgePillarFlag::EdgeNW)
                .set(BridgePillarFlag::EdgeSE);
        }

        _ => {
            draw_depot(world, ti);
            // Depots can't have bridges above so no blocked pillars.
        }
    }
    draw_bridge_middle(world, ti, blocked_pillars);
}

/// Draw a level crossing.
fn draw_level_crossing(world: &World<'_>, ti: &mut TileInfo) {
    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let axis = world.get_crossing_rail_axis(ti.tile);
    let offset = u32::from(axis.to_underlying());

    let rail_type = world.get_rail_type(ti.tile);
    let rti = get_rail_type_info(rail_type);

    let types = RoadAndTram::of_tile(world, ti.tile);

    // Draw base ground
    let (image, pal) = crossing_ground(world, ti.tile, rti, axis);
    draw_tile_ground(image, pal);

    draw_road_overlays(ti.tile, pal, types, [offset, offset], true);

    // Draw rail/PBS overlay
    let draw_pbs = game_mode() != GameMode::GM_MENU
        && settings_client().gui.show_track_reservation.get()
        && world.has_crossing_reservation(ti.tile);
    let pal = if draw_pbs { PALETTE_CRASH } else { PAL_NONE };
    if rti.uses_overlay() {
        let crossing = RailTypeSpriteGroup::RTSG_CROSSING;
        let rail =
            get_custom_rail_sprite(rti, ti.tile, crossing, TileContext::TCX_NORMAL, None) + offset;
        draw_tile_ground(rail, pal);

        if let Some(layout) = crossing_layout(world, ti.tile) {
            let to = TransparencyOption::TO_CATENARY;
            draw_rail_tile_seq(ti.position(), layout, to, rail.cast_signed(), 0, PAL_NONE);
        }
    } else if draw_pbs
        || types.tram.is_some()
        || types.road.is_some_and(RoadTypeInfoRef::uses_overlay)
    {
        // Add another rail overlay, unless there is only the base road sprite.
        let rail = if world.get_crossing_road_axis(ti.tile) == Axis::AXIS_Y {
            rti.single_x()
        } else {
            rti.single_y()
        };
        draw_tile_ground(rail, pal);
    }

    // Draw road, tram catenary
    draw_road_catenary(world, ti);

    // Draw rail catenary
    if has_rail_catenary_drawn(rail_type) {
        draw_rail_catenary(world, ti);
    }
}

/// The ground sprite of a level crossing and its palette. `axis` is that of the rail.
fn crossing_ground(
    world: &World<'_>,
    tile: TileIndex,
    rti: RailTypeInfoRef,
    axis: Axis,
) -> (SpriteID, PaletteID) {
    let roadside = world.get_roadside(tile);
    let as_snow_or_desert = draw_road_as_snow_or_desert(world.is_on_snow_or_desert(tile), roadside);

    let axis = u32::from(axis.to_underlying());
    // The sprite on grass, on snow or in the desert, and on pavement.
    let [grass, snow_or_desert, paved] = if rti.uses_overlay() {
        let image = SPR_ROAD_Y + axis;
        [image, image + 19, image - 19]
    } else {
        let mut image = rti.crossing() + axis;
        if world.is_crossing_barred(tile) {
            image += 2;
        }
        [image, image + 8, image + 4]
    };
    if as_snow_or_desert {
        return (snow_or_desert, PAL_NONE);
    }
    match roadside {
        Roadside::Barren => (grass, PALETTE_TO_BARE_LAND),
        Roadside::Grass => (grass, PAL_NONE),
        _ => (paved, PAL_NONE), // Paved
    }
}

/// The posts of a level crossing over rail with an overlay: none towards an adjacent crossing of
/// the same road.
fn crossing_layout(world: &World<'_>, tile: TileIndex) -> Option<&'static DrawTileSprites> {
    let road_axis = world.get_crossing_road_axis(tile);
    let dir1 = axis_to_diag_dir(road_axis);
    let dir2 = reverse_diag_dir(dir1);
    let is_adjacent = |dir| {
        let t = world.dimensions.tile_add_by_diag_dir(tile, dir);
        t.base() < world.shared.map_size()
            && world.is_level_crossing_tile(t)
            && world.get_crossing_road_axis(t) == road_axis
    };

    let adjacent = match (is_adjacent(dir1), is_adjacent(dir2)) {
        (false, false) => return Some(&CROSSING_LAYOUT),
        (true, false) => dir1,
        (false, true) => dir2,
        // Show no sprites
        (true, true) => return None,
    };
    Some(match adjacent {
        DiagDirection::DIAGDIR_NE => &CROSSING_LAYOUT_SW,
        DiagDirection::DIAGDIR_SE => &CROSSING_LAYOUT_NW,
        DiagDirection::DIAGDIR_SW => &CROSSING_LAYOUT_NE,
        _ => &CROSSING_LAYOUT_SE,
    })
}

/// The distance from the sprites of a depot in the table to those of a road type, and whether these
/// are default graphics. `is_tram` says whether it is a tram type.
fn depot_relocation(rti: RoadTypeInfoRef, tile: TileIndex, is_tram: bool) -> (i32, bool) {
    let to_road_depot = |sprite: SpriteID| sprite.wrapping_sub(SPR_ROAD_DEPOT).cast_signed();
    let relocation = custom_sprite(rti, tile, RoadTypeSpriteGroup::ROTSG_DEPOT);
    if relocation != 0 {
        return (to_road_depot(relocation), false);
    }
    if !rti.flags().test(RoadTypeFlag::Catenary) {
        return (0, true);
    }
    if newgrf::tram() == TramReplacement::TRAMWAY_REPLACE_DEPOT_WITH_TRACK
        && is_tram
        && !rti.uses_overlay()
    {
        // Sprites with track only work for default tram
        (to_road_depot(SPR_TRAMWAY_DEPOT_WITH_TRACK), false)
    } else {
        // Sprites without track are always better, if provided
        (to_road_depot(SPR_TRAMWAY_DEPOT_NO_TRACK), true)
    }
}

/// The road or tram track to draw on the ground of a depot with default graphics, if there is any.
fn depot_overlay(
    rti: RoadTypeInfoRef,
    tile: TileIndex,
    dir: DiagDirection,
    is_tram: bool,
) -> Option<SpriteID> {
    let offset = get_road_sprite_offset(Slope::SLOPE_FLAT, diag_dir_to_road_bits(dir));
    if rti.uses_overlay() {
        let ground = custom_sprite(rti, tile, RoadTypeSpriteGroup::ROTSG_OVERLAY);
        (ground != 0).then(|| ground + offset)
    } else {
        is_tram.then_some(SPR_TRAMWAY_OVERLAY + offset)
    }
}

/// Draw a depot.
fn draw_depot(world: &World<'_>, ti: &mut TileInfo) {
    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let palette = get_company_palette(world.owner(ti.tile));

    let types = RoadAndTram::of_tile(world, ti.tile);
    let is_tram = types.road.is_none();
    let rti = types.road.unwrap_or_else(|| types.only_tram());

    let (relocation, default_gfx) = depot_relocation(rti, ti.tile, is_tram);

    let dir = world.get_road_depot_direction(ti.tile);
    let dts = &ROAD_DEPOT[usize::from(dir.to_underlying())];
    draw_tile_ground(dts.ground.sprite, PAL_NONE);

    if default_gfx && let Some(overlay) = depot_overlay(rti, ti.tile, dir, is_tram) {
        draw_tile_ground(overlay, PAL_NONE);
    }

    let to = TransparencyOption::TO_BUILDINGS;
    draw_rail_tile_seq(ti.position(), dts, to, relocation, 0, palette);
}

/// `DrawRoadDepotSprite`: draw the road depot sprite at an offset in a window. `dir` is the
/// direction the depot must be facing and `rt` the road type of the depot to draw.
fn draw_road_depot_sprite(x: i32, y: i32, dir: DiagDirection, rt: RoadType) {
    let palette = get_company_palette(local_company(shared()));

    let rti = get_road_type_info(rt);
    let is_tram = road_type_is_tram(rt);
    let (relocation, default_gfx) = depot_relocation(rti, TileIndex::INVALID_TILE, is_tram);

    let dts = &ROAD_DEPOT[usize::from(dir.to_underlying())];
    draw_sprite(dts.ground.sprite, PAL_NONE, x, y, None, gui_zoom());

    if default_gfx && let Some(overlay) = depot_overlay(rti, TileIndex::INVALID_TILE, dir, is_tram)
    {
        draw_sprite(overlay, PAL_NONE, x, y, None, gui_zoom());
    }

    draw_rail_tile_seq_in_gui(x, y, dts, relocation, 0, palette);
}

/// `DrawRoadDepotSprite`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_road_depot_sprite(
    x: i32,
    y: i32,
    dir: DiagDirection,
    rt: RoadType,
) {
    draw_road_depot_sprite(x, y, dir, rt);
}

/// `DrawRoadCatenary`, for the C++ drawing.
///
/// # Safety
/// `ti` is the caller's tile. It may be `_cur_ti`, to which no reference is formed.
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_road_catenary(ti: *const TileInfo) {
    // SAFETY: This function's contract.
    let ti = unsafe { ti.read() };
    draw_road_catenary(&World::new(shared()), &ti);
}

/// `DrawRoadOverlays`, for the C++ drawing.
///
/// # Safety
/// As [`openttd_rust_draw_road_catenary`]. `road_rti` and `tram_rti` are each null or an element of
/// `_roadtypes`, and not both null if `draw_underlay` is set.
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_road_overlays(
    ti: *const TileInfo,
    pal: PaletteID,
    road_rti: *const RoadTypeInfo,
    tram_rti: *const RoadTypeInfo,
    road_offset: u32,
    tram_offset: u32,
    draw_underlay: bool,
) {
    let types = RoadAndTram::from_pointers(road_rti, tram_rti);
    let offsets = [road_offset, tram_offset];
    draw_road_overlays(read_field!(ti, tile), pal, types, offsets, draw_underlay);
}

/// `DrawRoadGroundSprites`, for the C++ drawing.
///
/// # Safety
/// As [`openttd_rust_draw_road_overlays`], with an underlay.
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_road_ground_sprites(
    ti: *const TileInfo,
    road: RoadBits,
    tram: RoadBits,
    road_rti: *const RoadTypeInfo,
    tram_rti: *const RoadTypeInfo,
    roadside: Roadside,
    snow_or_desert: bool,
) {
    let types = RoadAndTram::from_pointers(road_rti, tram_rti);
    let (tile, tileh) = (read_field!(ti, tile), read_field!(ti, tileh));
    draw_road_ground_sprites(tile, tileh, [road, tram], types, roadside, snow_or_desert);
}
