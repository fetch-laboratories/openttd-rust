/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing station tiles (`station_cmd.cpp`): rail stations, road stops, airports, docks, buoys, oil
//! rigs and waypoints, on their tiles and in the windows that place them.
//!
//! A tile of the original takes a row of [`STATION_DISPLAY_DATAS`]. A rail station of a `NewGRF`
//! may have layouts of its own, with or without registers, and its road stops and airport tiles
//! have the layout that their groups resolve to. All kinds of tile share the palette of the owner
//! and end with the sequence of their layout and the bridge above.
//!
//! # Contract
//!
//! The specs are live: they live while their `GRFFile` does, which outlives every game, and only
//! loading `NewGRF`s changes their layouts, which no draw reaches. So a layout is borrowed over the
//! resolves and draw calls that follow.

use super::get_station_bridgeable_tile_info;
use crate::airport::{INVALID_AIRPORTTILE, NEW_AIRPORTTILE_OFFSET};
use crate::base_station_base::BaseStation;
use crate::bitmath_func::{SetBitIterator, clr_bit8, has_bit, set_bit};
use crate::bridge_type::{BridgePillarFlags, BridgeableTileInfo};
use crate::clear_cmd::draw_clear_land_tile;
use crate::company_base::is_valid_id;
use crate::company_func::{get_company_palette, local_company};
use crate::direction_type::Axis;
use crate::elrail::draw::draw_rail_catenary;
use crate::elrail::has_rail_catenary_drawn;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::landscape::foundation::{draw_foundation, has_foundation_ne, has_foundation_nw};
use crate::landscape::{apply_pixel_foundation_to_slope, get_foundation_pixel_slope};
use crate::landscape_type::LandscapeType;
use crate::map_func::World;
use crate::newgrf::CanalFeature;
use crate::newgrf_airport::draw::draw_new_airport_tile;
use crate::newgrf_airport::{AirportTileSpec, get_translated_airport_tile_id};
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, StationCallbackMask};
use crate::newgrf_canal::get_canal_sprite;
use crate::newgrf_commons::{
    NewGRFSpriteLayout, SpriteLayoutOffsets, SpriteLayoutProcessor, TileContext,
    needs_preprocessing,
};
use crate::newgrf_railtype::get_custom_rail_sprite;
use crate::newgrf_roadstop::draw::get_road_stop_layout;
use crate::newgrf_roadstop::{
    RoadStopDrawMode, RoadStopDrawModes, RoadStopResolverObject, RoadStopScopeResolver,
    RoadStopSpec, RoadStopSpecFlag, road_stop_spec_of,
};
use crate::newgrf_roadtype::get_custom_road_sprite;
use crate::newgrf_spritegroup::RegisterSpan;
use crate::newgrf_station::draw::{
    draw_station_tile, layout_gfx, process_custom_station_relocation,
};
use crate::newgrf_station::{
    StationClassID, StationSpec, StationSpecFlag, get_custom_station_foundation_relocation,
    get_custom_station_relocation, get_station_callback, station_spec_of,
};
use crate::rail::{RailTrackOffset, RailTypeInfoRef, RailTypeSpriteGroup, get_rail_type_info};
use crate::rail_cmd::draw::{is_reservation_shown, piece};
use crate::rail_type::RailType;
use crate::road::{
    RoadTypeInfoRef, RoadTypeSpriteGroup, get_road_type_info, road_type_is_road, road_type_is_tram,
};
use crate::road_cmd::draw::{
    RoadAndTram, draw_road_catenary, draw_road_ground_sprites, draw_road_overlays,
};
use crate::road_func::axis_to_road_bits;
use crate::road_type::{RoadBits, RoadType};
use crate::services_assert::{native_assert, shared};
use crate::settings_type::settings_game;
use crate::slope_type::{Foundation, Slope};
use crate::snow_line::get_snow_line;
use crate::sprite::{
    DrawTileSeqStruct, DrawTileSprites, SpriteBounds, TILE_HEIGHT_EXTENT, TILE_SIZE_EXTENT,
    draw_rail_tile_seq, draw_rail_tile_seq_in_gui, ground_sprite_palette_transform,
    newgrf_ground_sprite,
};
use crate::sprites::{
    PAL_NONE, PALETTE_CRASH, PALETTE_MODIFIER_COLOUR, PALETTE_TO_GREY, SPR_FLAT_GRASS_TILE,
    SPR_FLAT_SNOW_DESERT_TILE, SPR_IMG_BUOY, SPR_MGLV_TRACK_X, SPR_MGLV_TRACK_X_SNOW,
    SPR_MGLV_TRACK_Y, SPR_MGLV_TRACK_Y_SNOW, SPR_MONO_TRACK_X, SPR_MONO_TRACK_X_SNOW,
    SPR_MONO_TRACK_Y, SPR_MONO_TRACK_Y_SNOW, SPR_RAIL_TRACK_X, SPR_RAIL_TRACK_X_SNOW,
    SPR_RAIL_TRACK_Y, SPR_RAIL_TRACK_Y_SNOW, SPR_TRAMWAY_TRAM, SPRITE_MODIFIER_CUSTOM_SPRITE,
};
use crate::station_map::{
    StationGfx, get_road_waypoint_roadside, is_road_waypoint_on_snow_or_desert,
};
use crate::station_type::StationType;
use crate::table::airporttile_ids::AirportTiles;
use crate::table::station_land::{
    STATION_DISPLAY_DATAS, STATION_DISPLAY_DATAS_AIRPORT_FLAG_GRASS_FENCE_NE,
    STATION_DISPLAY_DATAS_AIRPORT_FLAG_GRASS_FENCE_NE_2,
    STATION_DISPLAY_DATAS_AIRPORT_RADAR_FENCE_NE, STATION_DISPLAY_DATAS_AIRPORT_RADAR_FENCE_SW,
    STATION_DISPLAY_DATAS_AIRPORT_RADAR_GRASS_FENCE_SW,
};
use crate::tile_cmd::TileInfo;
use crate::tile_map::get_tropic_zone;
use crate::tile_type::{TILE_HEIGHT, TileIndex, TropicZone};
use crate::transparency::TransparencyOption;
use crate::tunnelbridge_cmd::draw::draw_bridge_middle;
use crate::viewport::sprites::{
    add_sortable_sprite_to_draw, draw_tile_ground, end_sprite_combine, offset_ground_sprite,
    start_sprite_combine,
};
use crate::viewport::store_cur_ti;
use crate::water_cmd::draw::{draw_shore_tile, draw_water_class_ground};
use crate::water_map::WaterClass;

/// `GetStationTileLayout`: get station tile layout for a station type and its station gfx. `st` is
/// the station type to draw and `gfx` the `StationGfx` of the tile to draw.
pub(crate) fn get_station_tile_layout(st: StationType, gfx: u8) -> &'static DrawTileSprites {
    let layouts = STATION_DISPLAY_DATAS[usize::from(st.to_underlying())];
    let gfx = usize::from(gfx);
    &layouts[if gfx >= layouts.len() { gfx & 1 } else { gfx }]
}

/// `SplitGroundSpriteForOverlay`: check whether a sprite is a track sprite, which can be replaced by
/// a non-track ground sprite and a rail overlay.
///
/// `ti` is positional info for the tile to decide snowyness etc., or `None` in a window, and
/// `ground` the ground sprite to draw. If it is suitable, returns the new non-track ground sprite
/// and the overlay to draw.
pub(crate) fn split_ground_sprite_for_overlay(
    ti: Option<(&World<'_>, &TileInfo)>,
    ground: SpriteID,
) -> Option<(SpriteID, RailTrackOffset)> {
    let (mut snow_desert, overlay_offset) = match ground {
        SPR_RAIL_TRACK_X | SPR_MONO_TRACK_X | SPR_MGLV_TRACK_X => (false, RailTrackOffset::RTO_X),
        SPR_RAIL_TRACK_Y | SPR_MONO_TRACK_Y | SPR_MGLV_TRACK_Y => (false, RailTrackOffset::RTO_Y),
        SPR_RAIL_TRACK_X_SNOW | SPR_MONO_TRACK_X_SNOW | SPR_MGLV_TRACK_X_SNOW => {
            (true, RailTrackOffset::RTO_X)
        }
        SPR_RAIL_TRACK_Y_SNOW | SPR_MONO_TRACK_Y_SNOW | SPR_MGLV_TRACK_Y_SNOW => {
            (true, RailTrackOffset::RTO_Y)
        }
        _ => return None,
    };

    if let Some((world, ti)) = ti {
        // Decide snow/desert from tile
        match settings_game().game_creation.landscape.get() {
            LandscapeType::Arctic => {
                snow_desert = ti.z.cast_unsigned() > u32::from(get_snow_line()) * TILE_HEIGHT;
            }
            LandscapeType::Tropic => {
                let tile = ti.tile;
                let zone = world.asserted(move |m| get_tropic_zone(m, tile));
                snow_desert = zone == TropicZone::TROPICZONE_DESERT;
            }
            _ => {}
        }
    }

    let ground = if snow_desert {
        SPR_FLAT_SNOW_DESERT_TILE
    } else {
        SPR_FLAT_GRASS_TILE
    };
    Some((ground, overlay_offset))
}

/// `GetStationBlockedPillars`: get blocked pillar information for a station tile. `layout` is the
/// tile layout of the station.
fn get_station_blocked_pillars(
    bridgeable_info: &[BridgeableTileInfo],
    layout: StationGfx,
) -> BridgePillarFlags {
    bridgeable_info
        .get(usize::from(layout.base()))
        .map_or(BridgePillarFlags::BRIDGEPILLARFLAGS_ALL, |info| {
            info.disallowed_pillars
        })
}

/// A rail station or waypoint of a `NewGRF`.
#[derive(Clone, Copy)]
struct CustomStation<'a> {
    /// The custom `NewGRF` station.
    statspec: &'a StationSpec,
    /// The station being drawn.
    st: *mut BaseStation,
    /// The graphics layout for the tile.
    tile_layout: u32,
}

/// `DrawCustomStationFoundations`: draw custom station foundations for a `NewGRF` station if
/// provided. Returns true iff a custom foundation was drawn.
fn draw_custom_station_foundations(
    world: &World<'_>,
    station: Option<CustomStation<'_>>,
    ti: &mut TileInfo,
) -> bool {
    let Some(CustomStation {
        statspec,
        st,
        tile_layout,
    }) = station
    else {
        return false;
    };
    // The parameter `StationGfx gfx`, which is narrower than the caller's layout.
    let gfx = layout_gfx(tile_layout);
    if !statspec.flags.test(StationSpecFlag::CustomFoundations) {
        return false;
    }

    /* Station has custom foundations.
     * Check whether the foundation continues beyond the tile's upper sides. */
    let (slope, z) = get_foundation_pixel_slope(world, ti.tile);
    let z = z.cast_unsigned();
    let continues = [
        !has_foundation_nw(world, ti.tile, slope, z),
        !has_foundation_ne(world, ti.tile, slope, z),
    ];
    let mut edge_info = 0;
    if continues[0] {
        set_bit(&mut edge_info, 0);
    }
    if continues[1] {
        set_bit(&mut edge_info, 1);
    }

    let image =
        get_custom_station_foundation_relocation(statspec, st, ti.tile, gfx.into(), edge_info);
    if image == 0 {
        return false;
    }

    let slope = usize::from(ti.tileh.to_underlying());
    if statspec.flags.test(StationSpecFlag::ExtendedFoundations) {
        /// `foundation_parts`.
        #[rustfmt::skip]
        static FOUNDATION_PARTS: [u8; 15] = [
            u8::MAX, u8::MAX, u8::MAX,       0, // Invalid,  Invalid,   Invalid,   SLOPE_SW
            u8::MAX,       1,       2,       3, // Invalid,  SLOPE_EW,  SLOPE_SE,  SLOPE_WSE
            u8::MAX,       4,       5,       6, // Invalid,  SLOPE_NW,  SLOPE_NS,  SLOPE_NWS
                  7,       8,       9,          // SLOPE_NE, SLOPE_ENW, SLOPE_SEN
        ];
        // Station provides extended foundations.
        native_assert!(slope < FOUNDATION_PARTS.len());
        let part = FOUNDATION_PARTS[slope];
        if part == u8::MAX {
            return false;
        }

        add_foundation_part(image, part, ti);
    } else {
        /// `composite_foundation_parts`: each set bit represents one of the eight composite sprites
        /// to be drawn. 'Invalid' entries will not drawn but are included for completeness.
        #[rustfmt::skip]
        static COMPOSITE_FOUNDATION_PARTS: [u8; 15] = [
            0b0000_0000, 0b1101_0001, 0b1110_0100, 0b1110_0000, // Invalid,  Invalid,   Invalid,   SLOPE_SW
            0b1100_1010, 0b1100_1001, 0b1100_0100, 0b1100_0000, // Invalid,  SLOPE_EW,  SLOPE_SE,  SLOPE_WSE
            0b1101_0010, 0b1001_0001, 0b1110_0100, 0b1010_0000, // Invalid,  SLOPE_NW,  SLOPE_NS,  SLOPE_NWS
            0b0100_1010, 0b0000_1001, 0b0100_0100,              // SLOPE_NE, SLOPE_ENW, SLOPE_SEN
        ];
        // Draw simple foundations, built up from 8 possible foundation sprites.
        native_assert!(slope < COMPOSITE_FOUNDATION_PARTS.len());
        let mut parts = COMPOSITE_FOUNDATION_PARTS[slope];

        // If foundations continue beyond the tile's upper sides then mask out the last two pieces.
        if continues[0] {
            clr_bit8(&mut parts, 6);
        }
        if continues[1] {
            clr_bit8(&mut parts, 7);
        }

        // We always have to draw at least one sprite, so if we have no parts to draw fall back to default foundation.
        if parts == 0 {
            return false;
        }

        start_sprite_combine();
        for i in SetBitIterator::new(parts.into()) {
            add_foundation_part(image, i, ti);
        }
        end_sprite_combine();
    }

    offset_ground_sprite(0, -TILE_HEIGHT.cast_signed());
    let dz = apply_pixel_foundation_to_slope(Foundation::FOUNDATION_LEVELED, &mut ti.tileh);
    ti.z = ti.z.wrapping_add_unsigned(dz);
    // What follows takes the tile from `_cur_ti` too, as after `draw_foundation`.
    store_cur_ti(*ti);

    true
}

/// Add a sprite of a custom foundation, whose sprites begin at `image`.
fn add_foundation_part(image: SpriteID, part: u8, ti: &TileInfo) {
    static BOUNDS: SpriteBounds = SpriteBounds::new(
        [0, 0, 0],
        [TILE_SIZE_EXTENT, TILE_SIZE_EXTENT, TILE_HEIGHT_EXTENT - 1],
    );
    let image = image + SpriteID::from(part);
    add_sortable_sprite_to_draw(image, PAL_NONE, ti.position(), &BOUNDS, false, None);
}

/// The palette of a station's tile.
fn station_palette(world: &World<'_>, tile: TileIndex) -> PaletteID {
    let owner = world.owner(tile);
    if is_valid_id(world.shared, owner) {
        get_company_palette(owner)
    } else {
        // Some stations are not owner by a company, namely oil rigs
        PALETTE_TO_GREY
    }
}

/// The end of `DrawTile_Station`: the sequence of the layout, moved by `total_offset` for original
/// sprites and by `relocation` for those of a `NewGRF`, and the bridge above.
fn draw_station_seq(
    world: &World<'_>,
    ti: &TileInfo,
    seq: &[DrawTileSeqStruct],
    [total_offset, relocation]: [u32; 2],
    palette: PaletteID,
    bridgeable_info: &[BridgeableTileInfo],
) {
    draw_rail_tile_seq(
        ti.position(),
        seq,
        TransparencyOption::TO_BUILDINGS,
        total_offset.cast_signed(),
        relocation,
        palette,
    );
    let gfx = world.get_station_gfx(ti.tile);
    draw_bridge_middle(world, ti, get_station_blocked_pillars(bridgeable_info, gfx));
}

/// `DrawTile_Station`. `ti` is a copy of `_cur_ti`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_station(world: &World<'_>, ti: &mut TileInfo) {
    let r#type = world.get_station_type(ti.tile);
    match r#type {
        StationType::Rail | StationType::RailWaypoint => draw_rail_station(world, ti, r#type),
        StationType::Airport => draw_airport(world, ti),
        StationType::Truck | StationType::Bus | StationType::RoadWaypoint => {
            draw_road_stop(world, ti, r#type);
        }
        _ => draw_water_station(world, ti, r#type),
    }
}

/// The `NewGRF` station `statspec` of a rail tile, with the layout that its callback chooses. `st` is
/// the station of the tile.
fn custom_station<'a>(
    world: &World<'_>,
    tile: TileIndex,
    statspec: &'a StationSpec,
    st: *mut BaseStation,
) -> CustomStation<'a> {
    let mut tile_layout = u32::from(world.get_station_gfx(tile).base());
    if statspec
        .callback_mask
        .test(StationCallbackMask::DrawTileLayout)
    {
        let cbid = CallbackID::CBID_STATION_DRAW_TILE_LAYOUT;
        let callback = get_station_callback(cbid, 0, 0, statspec, st, tile, RegisterSpan::EMPTY);
        if callback != CALLBACK_FAILED {
            tile_layout = u32::from(callback & !1) + axis_offset(world.get_rail_station_axis(tile));
        }
    }
    CustomStation {
        statspec,
        st,
        tile_layout,
    }
}

/// An axis as the offset of a layout.
fn axis_offset(axis: Axis) -> u32 {
    axis.to_underlying().into()
}

/// Run `draw` with the spec of a rail station, or `None` for null. The borrow ends with the draw.
#[expect(unsafe_code, reason = "borrows a live spec, which no draw changes")]
pub(crate) fn with_station_spec<R>(
    statspec: *const StationSpec,
    draw: impl FnOnce(Option<&StationSpec>) -> R,
) -> R {
    // SAFETY: The module's contract: a non-null spec is live, and nothing that a draw reaches
    // changes it.
    draw(unsafe { statspec.as_ref() })
}

/// Run `draw` with the spec of a road stop, or `None` for null. The borrow ends with the draw.
#[expect(unsafe_code, reason = "borrows a live spec, which no draw changes")]
pub(crate) fn with_road_stop_spec<R>(
    stopspec: *const RoadStopSpec,
    draw: impl FnOnce(Option<&RoadStopSpec>) -> R,
) -> R {
    // SAFETY: As `with_station_spec`.
    draw(unsafe { stopspec.as_ref() })
}

/// Draw a rail station or a rail waypoint.
fn draw_rail_station(world: &World<'_>, ti: &mut TileInfo, r#type: StationType) {
    // look for customization
    let mut st = std::ptr::null_mut();
    let statspec = station_spec_of(world, ti.tile, || {
        st = BaseStation::get_by_tile(world, ti.tile);
        st
    });
    with_station_spec(statspec, |statspec| {
        let station = statspec.map(|statspec| custom_station(world, ti.tile, statspec, st));
        draw_rail_station_of(world, ti, r#type, station);
    });
}

/// [`draw_rail_station`] with the `NewGRF` station of the tile, if it has one.
fn draw_rail_station_of(
    world: &World<'_>,
    ti: &mut TileInfo,
    r#type: StationType,
    station: Option<CustomStation<'_>>,
) {
    let rail_type = world.get_rail_type(ti.tile);
    let rti = get_rail_type_info(rail_type);
    let mut total_offset = rti.get_railtype_sprite_offset();

    // Ensure the chosen tile layout is valid for this custom station
    let layout = station.and_then(|station| {
        let layouts = station.statspec.renderdata.as_slice();
        if layouts.is_empty() {
            return None;
        }
        let axis = axis_offset(world.get_rail_station_axis(ti.tile));
        let layout = layouts.get(station.tile_layout as usize);
        Some(layout.unwrap_or_else(|| &layouts[axis as usize]))
    });
    let bridgeable_info = station.map_or_else(
        || get_station_bridgeable_tile_info(r#type),
        |station| station.statspec.bridgeable_info.as_slice(),
    );

    let palette = station_palette(world, ti.tile);

    if ti.tileh != Slope::SLOPE_FLAT && !draw_custom_station_foundations(world, station, ti) {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let mut processor = None;
    let mut relocation = 0;
    let mut ground_relocation = 0;
    if let Some(CustomStation { statspec, st, .. }) = station {
        let separate_ground = statspec.flags.test(StationSpecFlag::SeparateGround);
        if let Some(layout) = layout.filter(|layout| needs_preprocessing(layout)) {
            // Sprite layout which needs preprocessing
            let processor =
                processor.insert(preprocess(layout, total_offset, rti, separate_ground));
            process_custom_station_relocation(processor, statspec, st, ti.tile);
            total_offset = 0;
        } else {
            // Simple sprite layout
            relocation = get_custom_station_relocation(statspec, st, ti.tile, 0);
            ground_relocation = relocation;
            if separate_ground {
                ground_relocation = get_custom_station_relocation(statspec, st, ti.tile, 1);
            }
            ground_relocation = ground_relocation.wrapping_add(rti.fallback_railtype().into());
        }
    }
    // The processor owns heap, borrowed by the sequence.
    let (ground, seq) = match (&processor, layout) {
        (Some(processor), _) => processor.get_layout(),
        // The layout is drawn as it is.
        (None, Some(layout)) => (layout.ground, layout.seq.as_slice()),
        (None, None) => {
            let t = get_station_tile_layout(r#type, world.get_station_gfx(ti.tile).base());
            (t.ground, t.seq)
        }
    };

    draw_rail_ground(
        world,
        ti,
        rti,
        ground,
        [total_offset, ground_relocation],
        palette,
    );

    if has_rail_catenary_drawn(rail_type) {
        draw_rail_catenary(world, ti);
    }

    if r#type == StationType::RailWaypoint {
        // Don't offset the waypoint graphics; they're always the same.
        total_offset = 0;
    }

    let offsets = [total_offset, relocation];
    draw_station_seq(world, ti, seq, offsets, palette, bridgeable_info);
}

/// The processor of a layout of a rail station with registers, on a track of type `rti` whose
/// original sprites lie `total_offset` behind those of rail.
pub(crate) fn preprocess(
    layout: &NewGRFSpriteLayout,
    total_offset: u32,
    rti: RailTypeInfoRef,
    separate_ground: bool,
) -> SpriteLayoutProcessor<'_> {
    let offsets = SpriteLayoutOffsets {
        orig: total_offset,
        newgrf_ground: rti.fallback_railtype().into(),
        newgrf: 0,
    };
    SpriteLayoutProcessor::preprocess(layout, offsets, 0, separate_ground)
}

/// The ground sprite of a rail station moved by `total_offset` if it is an original sprite and by
/// `ground_relocation` if it is one of a `NewGRF`, as its palette is.
pub(crate) fn relocated_rail_ground(
    ground: PalSpriteID,
    [total_offset, ground_relocation]: [u32; 2],
    palette: PaletteID,
) -> PalSpriteID {
    let PalSpriteID { sprite, mut pal } = ground;
    let image = sprite.wrapping_add(if has_bit(sprite, SPRITE_MODIFIER_CUSTOM_SPRITE) {
        ground_relocation
    } else {
        total_offset
    });
    if has_bit(pal, SPRITE_MODIFIER_CUSTOM_SPRITE) {
        pal = pal.wrapping_add(ground_relocation);
    }
    PalSpriteID {
        sprite: image,
        pal: ground_sprite_palette_transform(image, pal, palette),
    }
}

/// Draw the ground of a rail station and its track, and the track again if it is reserved.
fn draw_rail_ground(
    world: &World<'_>,
    ti: &TileInfo,
    rti: RailTypeInfoRef,
    ground: PalSpriteID,
    offsets: [u32; 2],
    palette: PaletteID,
) {
    let split = if rti.uses_overlay() {
        split_ground_sprite_for_overlay(Some((world, ti)), ground.sprite)
    } else {
        None
    };
    let custom = |rtsg| get_custom_rail_sprite(rti, ti.tile, rtsg, TileContext::TCX_NORMAL, None);
    let is_reserved = || is_reservation_shown() && world.has_station_reservation(ti.tile);
    if let Some((image, overlay_offset)) = split {
        let ground = custom(RailTypeSpriteGroup::RTSG_GROUND);
        draw_tile_ground(image, PAL_NONE);
        draw_tile_ground(piece(ground, overlay_offset), PAL_NONE);

        if is_reserved() {
            let overlay = custom(RailTypeSpriteGroup::RTSG_OVERLAY);
            draw_tile_ground(piece(overlay, overlay_offset), PALETTE_CRASH);
        }
    } else {
        let ground = relocated_rail_ground(ground, offsets, palette);
        draw_tile_ground(ground.sprite, ground.pal);

        // PBS debugging, draw reserved tracks darker
        if is_reserved() {
            let track = if world.get_rail_station_axis(ti.tile) == Axis::AXIS_X {
                rti.single_x()
            } else {
                rti.single_y()
            };
            draw_tile_ground(track, PALETTE_CRASH);
        }
    }
}

/// Draw the ground of a tile that is no rail station, if its layout has one. No such ground is
/// moved.
fn draw_plain_ground(ground: PalSpriteID, palette: PaletteID) {
    if let Some(ground) = newgrf_ground_sprite(ground, 0, palette) {
        draw_tile_ground(ground.sprite, ground.pal);
    }
}

/// Draw the tile of an airport.
#[expect(unsafe_code, reason = "field-sized loads of a spec slot")]
fn draw_airport(world: &World<'_>, ti: &mut TileInfo) {
    // `GetAirportGfx`
    let mut gfx = get_translated_airport_tile_id(world.get_airport_station_gfx(ti.tile)).base();
    if gfx >= NEW_AIRPORTTILE_OFFSET {
        let ats = AirportTileSpec::get(StationGfx::from_base(gfx)).cast_const();
        // SAFETY: The contract of `newgrf_airport.rs`: a slot of the static array.
        let (has_sprite_groups, subst_id) = unsafe {
            (
                (*ats).grf_prop.has_sprite_groups(),
                (*ats).grf_prop.subst_id,
            )
        };
        if has_sprite_groups && draw_new_airport_tile(world, ti, ats) {
            return;
        }
        /* No sprite group (or no valid one) found, meaning no graphics associated.
         * Use the substitute one instead */
        native_assert!(subst_id != INVALID_AIRPORTTILE);
        gfx = substitute_gfx(subst_id);
    }
    let t = airport_tile_layout(world, ti.tile, gfx);

    let palette = station_palette(world, ti.tile);
    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let ground = relocated_rail_ground(t.ground, [0, 0], palette);
    draw_tile_ground(ground.sprite, ground.pal);
    let bridgeable_info = get_station_bridgeable_tile_info(StationType::Airport);
    draw_station_seq(world, ti, t.seq, [0, 0], palette, bridgeable_info);
}

/// `gfx = ats->grf_prop.subst_id`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the uint16_t subst_id to a StationGfx"
)]
const fn substitute_gfx(subst_id: u16) -> u8 {
    subst_id as u8
}

/// The layout of an original airport tile, of which some have one for each animation frame.
///
/// A tile of a `NewGRF` without a picture draws its substitute by its own frame, which may lie past
/// the frames of the substitute. The original then reads past its table. Here the tile has the
/// layout that the table of all tiles holds, which is empty.
fn airport_tile_layout(world: &World<'_>, tile: TileIndex, gfx: u8) -> &'static DrawTileSprites {
    let frames: &[DrawTileSprites] = match AirportTiles::from_underlying(gfx) {
        AirportTiles::APT_RADAR_GRASS_FENCE_SW => {
            &STATION_DISPLAY_DATAS_AIRPORT_RADAR_GRASS_FENCE_SW
        }
        AirportTiles::APT_GRASS_FENCE_NE_FLAG => &STATION_DISPLAY_DATAS_AIRPORT_FLAG_GRASS_FENCE_NE,
        AirportTiles::APT_RADAR_FENCE_SW => &STATION_DISPLAY_DATAS_AIRPORT_RADAR_FENCE_SW,
        AirportTiles::APT_RADAR_FENCE_NE => &STATION_DISPLAY_DATAS_AIRPORT_RADAR_FENCE_NE,
        AirportTiles::APT_GRASS_FENCE_NE_FLAG_2 => {
            &STATION_DISPLAY_DATAS_AIRPORT_FLAG_GRASS_FENCE_NE_2
        }
        _ => return get_station_tile_layout(StationType::Airport, gfx),
    };
    let frame = usize::from(world.get_animation_frame(tile));
    frames
        .get(frame)
        .unwrap_or_else(|| get_station_tile_layout(StationType::Airport, gfx))
}

/// Draw a dock, a buoy or an oil rig.
fn draw_water_station(world: &World<'_>, ti: &mut TileInfo, r#type: StationType) {
    let is_dock = r#type == StationType::Dock;
    let t = get_station_tile_layout(r#type, world.get_station_gfx(ti.tile).base());
    let palette = station_palette(world, ti.tile);

    // don't show foundation for docks
    if ti.tileh != Slope::SLOPE_FLAT && !is_dock {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let mut total_offset = 0;
    if r#type == StationType::Buoy {
        draw_water_class_ground(world, ti.tile, ti.tileh);
        let sprite = get_canal_sprite(world, CanalFeature::CF_BUOY, ti.tile);
        if sprite != 0 {
            total_offset = sprite.wrapping_sub(SPR_IMG_BUOY);
        }
    } else if is_dock || world.is_tile_on_water(ti.tile) {
        if ti.tileh == Slope::SLOPE_FLAT {
            draw_water_class_ground(world, ti.tile, ti.tileh);
        } else {
            native_assert!(is_dock);
            let direction = world.get_dock_direction(ti.tile);
            let water_tile = ti.tile + world.dimensions.tile_offs_by_diag_dir(direction);
            let wc = if world.has_tile_water_class(water_tile) {
                world.get_water_class(water_tile)
            } else {
                WaterClass::Invalid
            };
            if wc == WaterClass::Sea {
                draw_shore_tile(ti.tileh);
            } else {
                draw_clear_land_tile(ti.tileh, 3);
            }
        }
    } else {
        let ground = relocated_rail_ground(t.ground, [0, 0], palette);
        draw_tile_ground(ground.sprite, ground.pal);
    }

    let bridgeable_info = get_station_bridgeable_tile_info(r#type);
    draw_station_seq(
        world,
        ti,
        t.seq,
        [total_offset, 0],
        palette,
        bridgeable_info,
    );
}

/// Draw a bus stop, a truck stop or a road waypoint.
fn draw_road_stop(world: &World<'_>, ti: &mut TileInfo, r#type: StationType) {
    let mut st = std::ptr::null_mut();
    let stopspec = road_stop_spec_of(world, ti.tile, || {
        st = BaseStation::get_by_tile(world, ti.tile);
        st
    });
    with_road_stop_spec(stopspec, |stopspec| {
        draw_road_stop_of(world, ti, r#type, stopspec, st);
    });
}

/// [`draw_road_stop`] with the spec of the tile, if it has one, and then its station `st`.
fn draw_road_stop_of(
    world: &World<'_>,
    ti: &mut TileInfo,
    r#type: StationType,
    stopspec: Option<&RoadStopSpec>,
    st: *mut BaseStation,
) {
    let is_waypoint = r#type == StationType::RoadWaypoint;
    let view = world.get_station_gfx(ti.tile).base();
    let palette = station_palette(world, ti.tile);

    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let types = RoadAndTram::of_tile(world, ti.tile);
    if is_waypoint {
        draw_road_waypoint_ground(world, ti, types);
    }
    let mut draw_ground = !is_waypoint;

    let mut stop_draw_mode = RoadStopDrawModes::from_base(0);
    let mut object = None;
    let mut processor = None;
    if let Some(stopspec) = stopspec {
        stop_draw_mode = stopspec.draw_mode;
        let object = object.insert(RoadStopResolverObject::new(
            RoadStopScopeResolver::new(
                st,
                stopspec,
                ti.tile,
                RoadType::INVALID_ROADTYPE,
                r#type,
                view,
            ),
            CallbackID::CBID_NO_CALLBACK,
            0,
            0,
        ));
        if let Some((layout, register)) = get_road_stop_layout(object) {
            if stopspec.flags.test(RoadStopSpecFlag::DrawModeRegister) {
                stop_draw_mode = register;
            }
            if is_waypoint && stop_draw_mode.test(RoadStopDrawMode::WaypGround) {
                draw_ground = true;
            }
            processor = Some(layout);
        }
    }
    let (ground, seq) = processor.as_ref().map_or_else(
        || {
            let t = get_station_tile_layout(r#type, view);
            (t.ground, t.seq)
        },
        SpriteLayoutProcessor::get_layout,
    );

    // Draw ground sprite
    if draw_ground {
        draw_plain_ground(ground, palette);
    }

    let draws = |mode| stopspec.is_none() || stop_draw_mode.test(mode);
    if world.is_drive_through_stop_tile(ti.tile) {
        if !is_waypoint && draws(RoadStopDrawMode::Overlay) {
            let is_x = world.get_drive_through_stop_axis(ti.tile) == Axis::AXIS_X;
            let sprite_offset = u32::from(is_x);
            draw_road_overlays(ti.tile, PAL_NONE, types, [sprite_offset; 2], true);
        }
    } else {
        // Non-drivethrough road stops are only valid for roads.
        native_assert!(types.road.is_some() && types.tram.is_none());

        if draws(RoadStopDrawMode::Road)
            && let Some(road_rti) = types.road
            && road_rti.uses_overlay()
        {
            let ground = custom_road_sprite(road_rti, ti.tile, RoadTypeSpriteGroup::ROTSG_ROADSTOP);
            draw_tile_ground(ground + u32::from(view), PAL_NONE);
        }
    }

    if !stopspec.is_some_and(|spec| spec.flags.test(RoadStopSpecFlag::NoCatenary)) {
        // Draw road, tram catenary
        draw_road_catenary(world, ti);
    }

    let bridgeable_info = stopspec.map_or_else(
        || get_station_bridgeable_tile_info(r#type),
        |spec| spec.bridgeable_info.as_slice(),
    );
    draw_station_seq(world, ti, seq, [0, 0], palette, bridgeable_info);
}

/// Draw the road below a road waypoint.
fn draw_road_waypoint_ground(world: &World<'_>, ti: &mut TileInfo, types: RoadAndTram) {
    let tile = ti.tile;
    let bits = axis_to_road_bits(world.get_drive_through_stop_axis(tile));
    let bits_of = |rti: Option<RoadTypeInfoRef>| {
        if rti.is_some() {
            bits
        } else {
            RoadBits::ROAD_NONE
        }
    };

    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    draw_road_ground_sprites(
        tile,
        ti.tileh,
        [bits_of(types.road), bits_of(types.tram)],
        types,
        world.asserted(move |m| get_road_waypoint_roadside(m, tile)),
        world.asserted(move |m| is_road_waypoint_on_snow_or_desert(m, tile)),
    );
}

/// `GetCustomRoadSprite`, with the original's defaults.
fn custom_road_sprite(
    rti: RoadTypeInfoRef,
    tile: TileIndex,
    rtsg: RoadTypeSpriteGroup,
) -> SpriteID {
    get_custom_road_sprite(rti, tile, rtsg, TileContext::TCX_NORMAL, None)
}

/// Draw a sprite in a window, without a palette.
fn draw_plain_sprite(img: SpriteID, x: i32, y: i32) {
    draw_sprite(img, PAL_NONE, x, y, None, gui_zoom());
}

/// Draw the ground of a rail station in a window and the track on it, if the type of the track has
/// an overlay and the ground is an original track. Returns whether it was drawn.
pub(crate) fn draw_split_ground_in_gui(
    x: i32,
    y: i32,
    rti: RailTypeInfoRef,
    ground: SpriteID,
) -> bool {
    if !rti.uses_overlay() {
        return false;
    }
    let Some((img, overlay_offset)) = split_ground_sprite_for_overlay(None, ground) else {
        return false;
    };
    let rtsg = RailTypeSpriteGroup::RTSG_GROUND;
    let ground = get_custom_rail_sprite(
        rti,
        TileIndex::INVALID_TILE,
        rtsg,
        TileContext::TCX_NORMAL,
        None,
    );
    draw_plain_sprite(img, x, y);
    draw_plain_sprite(piece(ground, overlay_offset), x, y);
    true
}

/// Draw the road of a drive-through stop in a window. `view` is that of the stop.
pub(crate) fn draw_drive_through_road_in_gui(x: i32, y: i32, roadtype: RoadType, view: u32) {
    let rti = get_road_type_info(roadtype);
    let sprite_offset = 5 - view;

    // Road underlay takes precedence over tram
    if rti.uses_overlay() {
        let ground = custom_road_sprite(
            rti,
            TileIndex::INVALID_TILE,
            RoadTypeSpriteGroup::ROTSG_GROUND,
        );
        draw_plain_sprite(ground + sprite_offset, x, y);

        let overlay = custom_road_sprite(
            rti,
            TileIndex::INVALID_TILE,
            RoadTypeSpriteGroup::ROTSG_OVERLAY,
        );
        if overlay != 0 {
            draw_plain_sprite(overlay + sprite_offset, x, y);
        }
    } else if road_type_is_tram(roadtype) {
        draw_plain_sprite(SPR_TRAMWAY_TRAM + sprite_offset, x, y);
    }
}

/// Draw the road of a bay stop in a window, if its type has an overlay. `view` is that of the stop.
pub(crate) fn draw_bay_road_in_gui(x: i32, y: i32, rti: RoadTypeInfoRef, view: u32) {
    if rti.uses_overlay() {
        let ground = custom_road_sprite(
            rti,
            TileIndex::INVALID_TILE,
            RoadTypeSpriteGroup::ROTSG_ROADSTOP,
        );
        draw_plain_sprite(ground + view, x, y);
    }
}

/// `StationPickerDrawSprite`: draw a station of the original in a window. `railtype` or `roadtype`
/// is `INVALID_RAILTYPE` or `INVALID_ROADTYPE` where the station has none, and `image` is the
/// `StationGfx` of the tile to draw.
pub(crate) fn station_picker_draw_sprite(
    x: i32,
    y: i32,
    st: StationType,
    railtype: RailType,
    roadtype: RoadType,
    image: u8,
) {
    let pal = get_company_palette(local_company(shared()));
    let t = get_station_tile_layout(st, image);
    let railtype_info =
        (railtype != RailType::INVALID_RAILTYPE).then(|| get_rail_type_info(railtype));
    let mut total_offset = railtype_info.map_or(0, RailTypeInfoRef::get_railtype_sprite_offset);

    let img = t.ground.sprite;
    if !railtype_info.is_some_and(|rti| draw_split_ground_in_gui(x, y, rti, img)) {
        let pal = if has_bit(img, PALETTE_MODIFIER_COLOUR) {
            pal
        } else {
            PAL_NONE
        };
        draw_sprite(img + total_offset, pal, x, y, None, gui_zoom());
    }

    if roadtype != RoadType::INVALID_ROADTYPE {
        let view = u32::from(image);
        if view >= 4 {
            // Drive-through stop
            draw_drive_through_road_in_gui(x, y, roadtype, view);
        } else if road_type_is_road(roadtype) {
            // Bay stop
            draw_bay_road_in_gui(x, y, get_road_type_info(roadtype), view);
        }
    }

    // Default waypoint has no railtype specific sprites
    if st == StationType::RailWaypoint || st == StationType::RoadWaypoint {
        total_offset = 0;
    }
    draw_rail_tile_seq_in_gui(x, y, t.seq, total_offset.cast_signed(), 0, pal);
}

/// `StationPickerDrawSprite`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_station_picker_draw_sprite(
    x: i32,
    y: i32,
    st: StationType,
    railtype: RailType,
    roadtype: RoadType,
    image: u8,
) {
    station_picker_draw_sprite(x, y, st, railtype, roadtype, image);
}

/// `DrawWaypointSprite`: draw a waypoint. `x` and `y` are its coordinates, `station_class` the station
/// class, `spec_index` the station type within the class and `railtype` the `RailType` to use.
fn draw_waypoint_sprite(
    x: i32,
    y: i32,
    station_class: StationClassID,
    spec_index: u16,
    railtype: RailType,
) {
    let axis = Axis::AXIS_X;
    if !draw_station_tile(x, y, railtype, axis, station_class, spec_index.into()) {
        station_picker_draw_sprite(
            x,
            y,
            StationType::RailWaypoint,
            railtype,
            RoadType::INVALID_ROADTYPE,
            axis.to_underlying(),
        );
    }
}

/// `DrawWaypointSprite`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_waypoint_sprite(
    x: i32,
    y: i32,
    station_class: StationClassID,
    spec_index: u16,
    railtype: RailType,
) {
    draw_waypoint_sprite(x, y, station_class, spec_index, railtype);
}
