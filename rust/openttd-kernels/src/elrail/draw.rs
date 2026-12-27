/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Displaying wires and pylons for electric railways (`elrail.cpp`).
//!
//! # Basics
//!
//! ## Tile Types
//!
//! We have two different types of tiles in the drawing code:
//! Normal Railway Tiles (NRTs) which can have more than one track on it, and
//! Special Railways tiles (SRTs) which have only one track (like crossings, depots
//! stations, etc).
//!
//! ## Location Categories
//!
//! All tiles are categorized into three location groups (TLG):
//! - Group 0: Tiles with both an even X coordinate and an even Y coordinate
//! - Group 1: Tiles with an even X and an odd Y coordinate
//! - Group 2: Tiles with an odd X and an even Y coordinate
//! - Group 3: Tiles with both an odd X and Y coordinate.
//!
//! ## Pylon Points
//!
//! ### Control Points
//!
//! A Pylon Control Point (PCP) is a position where a wire (or rather two)
//! is mounted onto a pylon.
//! Each NRT does contain 4 PCPs which are bitmapped to a byte
//! variable and are represented by the [`DiagDirection`] enum.
//!
//! Each track ends on two PCPs and thus requires one pylon on each end. However,
//! there is one exception: Straight-and-level tracks only have one pylon every
//! other tile.
//!
//! Now on each edge there are two PCPs: One from each adjacent tile. Both PCPs
//! are merged using an OR operation (i. e. if one tile needs a PCP at the position
//! in question, both tiles get it).
//!
//! ### Position Points
//!
//! A Pylon Position Point (PPP) is a position where a pylon is located on the
//! ground. Each PCP owns 8 in (45 degree steps) PPPs that are located around
//! it. PPPs are represented using the [`Direction`] enum. Each track bit has PPPs
//! that are impossible (because the pylon would be situated on the track) and
//! some that are preferred (because the pylon would be rectangular to the track).
//!
//! `docs/elrail_tile.png` and `docs/elrail_track.png` show them.

use super::has_rail_catenary;
use crate::bitmath_func::{gb, has_at_most_one_bit, has_bit};
use crate::bridge::get_bridge_foundation;
use crate::direction_func::{diag_dir_to_axis, reverse_diag_dir, reverse_dir};
use crate::direction_type::{Axis, DiagDirection, DiagDirections, Direction, Directions};
use crate::gfx_type::SpriteID;
use crate::landscape::apply_foundation_to_slope;
use crate::map_func::World;
use crate::movement::{self, get_rail_foundation};
use crate::newgrf_commons::TileContext;
use crate::newgrf_railtype::get_custom_rail_sprite;
use crate::rail::{RailTypeSpriteGroup, get_rail_type_info};
use crate::rail_map::RailTileType;
use crate::rail_type::RailType;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::slope_func::{
    get_halftile_slope_corner, inclined_slope, is_halftile_slope, is_steep_slope,
};
use crate::slope_type::{Corner, Foundation, Slope};
use crate::sprite::{Coord3D, SpriteBounds};
use crate::sprites::{PAL_NONE, SPR_PYLON_BASE, SPR_WIRE_BASE};
use crate::table::elrail_data::{
    ALLOWED_PPP_ON_PCP, DISALLOWED_PPP_OF_TRACK_AT_PCP, IGNORED_PCP, OWNED_PPP_ON_PCP,
    PCP_POSITIONS, PPP_ORDER, PREFERRED_PPP_OF_TRACK_AT_PCP, PYLON_SPRITES,
    RAIL_CATENARY_SPRITE_DATA, RAIL_CATENARY_SPRITE_DATA_DEPOT, RAIL_CATENARY_SPRITE_DATA_TUNNEL,
    RAIL_WIRES, RailCatenarySprite, SortableSpriteStruct, TRACK_SOURCE_TILE, TRACKS_AT_PCP,
    TileLocationGroup, TileSource, X_PCP_OFFSETS, X_PPP_OFFSETS, Y_PCP_OFFSETS, Y_PPP_OFFSETS,
};
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TILE_HEIGHT, TILE_SIZE, TileIndex, TileType};
use crate::track_func::{
    diag_dir_to_diag_track_bits, diagdir_reaches_trackdirs, diagdir_reaches_tracks,
    set_track_bit_iterator, track_status_to_track_bits, track_to_track_bits,
    trackdir_bits_to_track_bits, tracks_overlap,
};
use crate::track_type::{Track, TrackBits, TrackdirBits};
use crate::transparency::{TransparencyOption, is_transparency_set};
use crate::transport_type::TransportType;
use crate::tunnelbridge::get_tunnel_bridge_length;
use crate::viewport::sprites::add_sortable_sprite_to_draw;
use crate::viewport_type::BB_HEIGHT_UNDER_BRIDGE;

/// The bounding box of a pylon.
static PYLON_BOUNDS: SpriteBounds = SpriteBounds {
    origin: Coord3D { x: -1, y: -1, z: 0 },
    extent: Coord3D {
        x: 1,
        y: 1,
        z: BB_HEIGHT_UNDER_BRIDGE,
    },
    offset: Coord3D { x: 1, y: 1, z: 0 },
};

/// The index of a direction in a table.
fn index(dir: DiagDirection) -> usize {
    usize::from(dir.to_underlying())
}

/// `HasBit(tracks, track)`.
fn has_track_bit(tracks: TrackBits, track: Track) -> bool {
    has_bit(tracks.to_underlying(), track.to_underlying())
}

/// `GetTileLocationGroup`: get the tile location group of a tile.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original casts the sum, at most 3, to the uint8_t of a TileLocationGroup"
)]
fn get_tile_location_group(world: &World<'_>, t: TileIndex) -> TileLocationGroup {
    TileLocationGroup::from_underlying(
        ((gb(world.dimensions.tile_x(t), 0, 1) << 1) + gb(world.dimensions.tile_y(t), 0, 1)) as u8,
    )
}

/// `GetRailTrackBitsUniversal`: finds which Electrified Rail Bits are present on a given tile `t`.
/// `override_pcp` is the PCP override, can be `None`. Returns the trackbits of the tile if it is
/// electrified.
fn get_rail_track_bits_universal(
    world: &World<'_>,
    t: TileIndex,
    override_pcp: Option<&mut DiagDirections>,
) -> TrackBits {
    let has_catenary = || has_rail_catenary(world.get_rail_type(t));
    match world.kind(t) {
        TileType::MP_RAILWAY if has_catenary() => match world.get_rail_tile_type(t) {
            RailTileType::Normal | RailTileType::Signals => world.get_track_bits(t),
            _ => TrackBits::TRACK_BIT_NONE,
        },

        TileType::MP_TUNNELBRIDGE
            if world.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL
                && has_catenary() =>
        {
            let direction = world.get_tunnel_bridge_direction(t);
            if let Some(override_pcp) = override_pcp
                && (world.is_tunnel(t)
                    || get_tunnel_bridge_length(world.dimensions, t, world.get_other_bridge_end(t))
                        > 0)
            {
                *override_pcp = DiagDirections::from_element(direction);
            }
            diag_dir_to_diag_track_bits(direction)
        }

        TileType::MP_ROAD if world.is_level_crossing(t) && has_catenary() => {
            world.get_crossing_rail_bits(t)
        }

        TileType::MP_STATION if world.has_station_rail(t) && has_catenary() => {
            track_to_track_bits(world.get_rail_station_track(t))
        }

        _ => TrackBits::TRACK_BIT_NONE,
    }
}

/// The trackdirs of a tile that need no catenary, because the neighbour tile they lead to or come
/// from is not electrified or has no tracks there.
fn get_unwired_trackdirs(world: &World<'_>, t: TileIndex) -> TrackdirBits {
    let mut neighbour_tdb = TrackdirBits::TRACKDIR_BIT_NONE;
    for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        /* If the neighbour tile is either not electrified or has no tracks that can be reached
         * from this tile, mark all trackdirs that can be reached from the neighbour tile
         * as needing no catenary. We make an exception for blocked station tiles with a matching
         * axis that still display wires to preserve visual continuity. */
        let next_tile = world.dimensions.tile_add_by_diag_dir(t, d);
        let rt = world.get_tile_rail_type(next_tile);
        let is_reached = || {
            let status = movement::table(world.shared).get_tile_track_status_in_world(
                world,
                next_tile,
                TransportType::TRANSPORT_RAIL,
                0,
                DiagDirection::INVALID_DIAGDIR,
            );
            track_status_to_track_bits(status) & diagdir_reaches_tracks(d)
                != TrackBits::TRACK_BIT_NONE
        };
        let is_wired_station = || {
            world.has_station_tile_rail(next_tile)
                && world.get_rail_station_axis(next_tile) == diag_dir_to_axis(d)
                && world.can_station_tile_have_wires(next_tile)
        };
        if rt == RailType::INVALID_RAILTYPE
            || !has_rail_catenary(rt)
            || (!is_reached() && !is_wired_station())
        {
            neighbour_tdb |= diagdir_reaches_trackdirs(reverse_diag_dir(d));
        }
    }
    neighbour_tdb
}

/// `MaskWireBits`: masks out track bits when neighbouring tiles are unelectrified.
fn mask_wire_bits(world: &World<'_>, t: TileIndex, tracks: TrackBits) -> TrackBits {
    /* Single track bits are never masked out. */
    if has_at_most_one_bit(u64::from(tracks.to_underlying())) {
        return tracks;
    }

    if !world.is_plain_rail_tile(t) {
        return tracks;
    }

    let neighbour_tdb = get_unwired_trackdirs(world, t);
    // The tracks of which no trackdir is marked, and those of which not both are.
    let none_marked = !trackdir_bits_to_track_bits(neighbour_tdb);
    let not_both_marked = {
        let [towards, back] = neighbour_tdb.to_underlying().to_le_bytes();
        !(TrackBits::from_underlying(towards & back) & TrackBits::TRACK_BIT_MASK)
    };

    /* If the tracks from either a diagonal crossing or don't overlap, both
     * trackdirs have to be marked to mask the corresponding track bit. Else
     * one marked trackdir is enough the mask the track bit. */
    let mut mask;
    if tracks == TrackBits::TRACK_BIT_CROSS || !tracks_overlap(tracks) {
        /* If the tracks form either a diagonal crossing or don't overlap, both
         * trackdirs have to be marked to mask the corresponding track bit. */
        mask = not_both_marked;
        /* If that results in no masked tracks and it is not a diagonal crossing,
         * require only one marked trackdir to mask. */
        if tracks != TrackBits::TRACK_BIT_CROSS
            && mask & TrackBits::TRACK_BIT_MASK == TrackBits::TRACK_BIT_MASK
        {
            mask = none_marked;
        }
    } else {
        /* Require only one marked trackdir to mask the track. */
        mask = none_marked;
        /* If that results in an empty set, require both trackdirs for diagonal track. */
        if tracks & mask == TrackBits::TRACK_BIT_NONE {
            mask |= not_both_marked & TrackBits::TRACK_BIT_CROSS;
            /* If that still is not enough, require both trackdirs for any track. */
            if tracks & mask == TrackBits::TRACK_BIT_NONE {
                mask = not_both_marked;
            }
        }
    }

    /* Mask the tracks only if at least one track bit would remain. */
    if tracks & mask == TrackBits::TRACK_BIT_NONE {
        tracks
    } else {
        tracks & mask
    }
}

/// `GetWireBase`: get the base wire sprite to use.
fn get_wire_base(world: &World<'_>, tile: TileIndex, context: TileContext) -> SpriteID {
    let rti = get_rail_type_info(world.get_rail_type(tile));
    match get_custom_rail_sprite(rti, tile, RailTypeSpriteGroup::RTSG_WIRES, context, None) {
        0 => SPR_WIRE_BASE,
        wires => wires,
    }
}

/// `GetPylonBase`: get the base pylon sprite to use.
fn get_pylon_base(world: &World<'_>, tile: TileIndex, context: TileContext) -> SpriteID {
    let rti = get_rail_type_info(world.get_rail_type(tile));
    match get_custom_rail_sprite(rti, tile, RailTypeSpriteGroup::RTSG_PYLONS, context, None) {
        0 => SPR_PYLON_BASE,
        pylons => pylons,
    }
}

/// `AdjustTileh`: corrects the tileh for certain tile types. Returns an effective tileh for the
/// track on the tile.
fn adjust_tileh(world: &World<'_>, tile: TileIndex, tileh: Slope) -> Slope {
    if !world.is_tile_type(tile, TileType::MP_TUNNELBRIDGE) {
        tileh
    } else if world.is_tunnel(tile) {
        Slope::SLOPE_STEEP // XXX - Hack to make tunnel entrances to always have a pylon
    } else if tileh != Slope::SLOPE_FLAT {
        Slope::SLOPE_FLAT
    } else {
        inclined_slope(world.get_tunnel_bridge_direction(tile), || not_reached())
    }
}

/// `GetSlopePixelZ(x, y, true)`.
fn get_track_pixel_z(world: &World<'_>, x: i32, y: i32) -> i32 {
    movement::table(world.shared).get_slope_pixel_z_in(world, x, y, true)
}

/// `GetPCPElevation`: returns the Z position of a Pylon Control Point. `tile` is the tile the
/// pylon should stand on and `pcp_pos` the PCP of the tile.
fn get_pcp_elevation(world: &World<'_>, tile: TileIndex, pcp_pos: DiagDirection) -> i32 {
    /* The elevation of the "pylon"-sprite should be the elevation at the PCP.
     * PCPs are always on a tile edge.
     *
     * This position can be outside of the tile, i.e. ?_pcp_offset == TILE_SIZE > TILE_SIZE - 1.
     * So we have to move it inside the tile, because if the neighboured tile has a foundation,
     * that does not smoothly connect to the current tile, we will get a wrong elevation from
     * GetSlopePixelZ().
     *
     * When we move the position inside the tile, we will get a wrong elevation if we have a slope.
     * To catch all cases we round the Z position to the next (TILE_HEIGHT / 2).
     * This will return the correct elevation for slopes and will also detect non-continuous
     * elevation on edges.
     *
     * Also note that the result of GetSlopePixelZ() is very special on bridge-ramps.
     */
    const HALF_TILE_HEIGHT: u32 = TILE_HEIGHT / 2;
    const LAST: i32 = TILE_SIZE.cast_signed() - 1;

    let inside = |tile_pos: u32, offset: i8| {
        (tile_pos * TILE_SIZE)
            .cast_signed()
            .wrapping_add(i32::from(offset).min(LAST))
    };
    let z = get_track_pixel_z(
        world,
        inside(world.dimensions.tile_x(tile), X_PCP_OFFSETS[index(pcp_pos)]),
        inside(world.dimensions.tile_y(tile), Y_PCP_OFFSETS[index(pcp_pos)]),
    );
    /* Round the Z to the nearest half tile height. */
    (z.cast_unsigned().wrapping_add(HALF_TILE_HEIGHT / 2) / HALF_TILE_HEIGHT * HALF_TILE_HEIGHT)
        .cast_signed()
}

/// Add a sprite of the catenary, which is transparent when the player wants it so.
fn add_catenary_sprite(image: SpriteID, world: Coord3D<i32>, bounds: &SpriteBounds) {
    let transparent = is_transparency_set(TransparencyOption::TO_CATENARY);
    add_sortable_sprite_to_draw(image, PAL_NONE, world, bounds, transparent, None);
}

/// Add a wire over a tile at the height `z`.
fn add_wire(wire_base: SpriteID, sss: &SortableSpriteStruct, ti: &TileInfo, z: i32) {
    let image = wire_base.wrapping_add(sss.image_offset.to_underlying().into());
    add_catenary_sprite(image, Coord3D { z, ..ti.position() }, &sss.bounds);
}

/// Add a pylon at the PPP `place` of the PCP `edge` of a tile, at the height `z`.
fn add_pylon(pylon_base: SpriteID, ti: &TileInfo, edge: DiagDirection, place: Direction, z: i32) {
    let (edge, place) = (index(edge), usize::from(place.to_underlying()));
    let move_by = |at: i32, pcp_offset: i8, ppp_offset: i8| {
        at.wrapping_add(pcp_offset.into())
            .wrapping_add(ppp_offset.into())
    };
    let world = Coord3D {
        x: move_by(ti.x, X_PCP_OFFSETS[edge], X_PPP_OFFSETS[place]),
        y: move_by(ti.y, Y_PCP_OFFSETS[edge], Y_PPP_OFFSETS[place]),
        z,
    };
    let image = pylon_base.wrapping_add(PYLON_SPRITES[place].to_underlying().into());
    add_catenary_sprite(image, world, &PYLON_BOUNDS);
}

/// `DrawRailCatenaryOnTunnel`: draws wires on a tunnel tile.
///
/// `DrawTile_TunnelBridge` calls this function to draw the wires as `SpriteCombine` with the
/// tunnel roof.
#[inline(never)] // Callgrind names it.
fn draw_rail_catenary_on_tunnel(world: &World<'_>, ti: &TileInfo) {
    let dir = world.get_tunnel_bridge_direction(ti.tile);

    let wire_base = get_wire_base(world, ti.tile, TileContext::TCX_NORMAL);

    let sss = &RAIL_CATENARY_SPRITE_DATA_TUNNEL[index(dir)];
    add_wire(wire_base, sss, ti, world.tile_pixel_z(ti.tile));
}

/// The track of one of the two tiles at an edge.
///
/// Pylons are placed on a tile edge, so we need to take into account the track configuration of 2
/// adjacent tiles: the current tile (home tile) and the neighbour.
struct TrackTile {
    /// The electrified tracks.
    track_config: TrackBits,
    /// Those of them that have a wire.
    wire_config: TrackBits,
    /// If a track bit is present that is not in the main direction, the track is level.
    is_flat: bool,
    /// The effective slope of the track.
    tileh: Slope,
}

impl TrackTile {
    /// A tile with these tracks and wires on this slope.
    fn new(track_config: TrackBits, wire_config: TrackBits, tileh: Slope) -> Self {
        let level = TrackBits::TRACK_BIT_HORZ | TrackBits::TRACK_BIT_VERT;
        Self {
            track_config,
            wire_config,
            is_flat: track_config & level != TrackBits::TRACK_BIT_NONE,
            tileh,
        }
    }

    /// What `neighbour`, beyond the edge `i` of the home tile, has. `elevation` is that of the
    /// home tile's PCP.
    fn of_neighbour(
        world: &World<'_>,
        neighbour: TileIndex,
        i: DiagDirection,
        elevation: i32,
    ) -> Self {
        /* Here's one of the main headaches. GetTileSlope does not correct for possibly
         * existing foundataions, so we do have to do that manually later on.*/
        let mut tileh = world.tile_slope(neighbour);
        let mut track_config = get_rail_track_bits_universal(world, neighbour, None);
        let mut wire_config = mask_wire_bits(world, neighbour, track_config);
        let is_tunnel_beside =
            world.is_tunnel_tile(neighbour) && i != world.get_tunnel_bridge_direction(neighbour);

        /* Ignore station tiles that allow neither wires nor pylons. */
        let is_bare_station = || {
            world.is_rail_station_tile(neighbour)
                && !world.can_station_tile_have_pylons(neighbour)
                && !world.can_station_tile_have_wires(neighbour)
        };

        /* If the neighboured tile does not smoothly connect to the current tile (because of a
         * foundation), we have to draw all pillars on the current tile. */
        let is_connected = || elevation == get_pcp_elevation(world, neighbour, reverse_diag_dir(i));

        if is_tunnel_beside || is_bare_station() || !is_connected() {
            track_config = TrackBits::TRACK_BIT_NONE;
            wire_config = TrackBits::TRACK_BIT_NONE;
        }

        /* Station and road crossings are always "flat", so adjust the tileh accordingly */
        if world.is_tile_type(neighbour, TileType::MP_STATION)
            || world.is_tile_type(neighbour, TileType::MP_ROAD)
        {
            tileh = Slope::SLOPE_FLAT;
        }

        /* Read the foundations if they are present, and adjust the tileh */
        let mut foundation = Foundation::FOUNDATION_NONE;
        if track_config != TrackBits::TRACK_BIT_NONE
            && world.is_tile_type(neighbour, TileType::MP_RAILWAY)
            && has_rail_catenary(world.get_rail_type(neighbour))
        {
            foundation = get_rail_foundation(tileh, track_config);
        }
        if world.is_bridge_tile(neighbour) {
            let axis = diag_dir_to_axis(world.get_tunnel_bridge_direction(neighbour));
            foundation = get_bridge_foundation(tileh, axis);
        }

        apply_foundation_to_slope(foundation, &mut tileh);

        /* Half tile slopes coincide only with horizontal/vertical track.
         * Faking a flat slope results in the correct sprites on positions. */
        if is_halftile_slope(tileh) {
            tileh = Slope::SLOPE_FLAT;
        }

        let tileh = adjust_tileh(world, neighbour, tileh);
        Self::new(track_config, wire_config, tileh)
    }
}

/// The PPPs of a PCP that a tile's tracks use.
struct PylonPoints {
    /// Whether a wire ends at the PCP.
    is_used: bool,
    /// Those perpendicular to the tracks, or in extension of a track that ends here.
    preferred: Directions,
    /// Those that no track runs over.
    allowed: Directions,
}

/// Find the PPPs of the PCP at the edge `i` between two tiles, of which there are none if no wire
/// ends there.
/// `is_far_ramp` is whether the neighbour is a bridge head that shows away from the home tile.
fn find_pylon_points(
    i: DiagDirection,
    home: &TrackTile,
    neighbour: &TrackTile,
    is_far_ramp: bool,
) -> PylonPoints {
    let mut is_used = false;
    // We start with preferring everything (end-of-line in any direction)
    let mut preferred = Directions::DIRECTIONS_ALL;
    let mut allowed = ALLOWED_PPP_ON_PCP[index(i)];

    /* We cycle through all the existing tracks at a PCP and see what
     * PPPs we want to have, or may not have at all */
    let tracks = TRACKS_AT_PCP[index(i)].iter();
    for (&track, &source) in tracks.zip(&TRACK_SOURCE_TILE[index(i)]) {
        let is_home = source == TileSource::TS_HOME;
        /* Next to us, we have a bridge head, don't worry about that one, if it shows away from
         * us */
        if !is_home && is_far_ramp {
            continue;
        }

        /* We check whether the track in question is present in the tile
         * (TrackSourceTile) */
        let tile = if is_home { home } else { neighbour };
        let mut pcp_pos = i;
        if has_track_bit(tile.wire_config, track) {
            /* track found, if track is in the neighbour tile, adjust the number
             * of the PCP for preferred/allowed determination*/
            pcp_pos = if is_home { i } else { reverse_diag_dir(i) };
            is_used = true; // This PCP is in use
            preferred &=
                PREFERRED_PPP_OF_TRACK_AT_PCP[usize::from(track.to_underlying())][index(pcp_pos)];
        }

        if has_track_bit(tile.track_config, track) {
            allowed = allowed.without(
                DISALLOWED_PPP_OF_TRACK_AT_PCP[usize::from(track.to_underlying())][index(pcp_pos)],
            );
        }
    }

    /* Deactivate all PPPs if PCP is not used */
    if !is_used {
        preferred = Directions::EMPTY;
        allowed = Directions::EMPTY;
    }

    PylonPoints {
        is_used,
        preferred,
        allowed,
    }
}

/// Find where the tile that owns a PPP of the PCP `i` draws its pylon there, of the `allowed`
/// PPPs. `None` if there is no such place, or if the neighbour draws the pylon.
fn find_pylon_place(
    i: DiagDirection,
    tlg: TileLocationGroup,
    allowed: Directions,
    neighbour: &TrackTile,
) -> Option<Direction> {
    for &temp in &PPP_ORDER[index(i)][usize::from(tlg.to_underlying())] {
        if allowed.test(temp) {
            /* Don't build the pylon if it would be outside the tile */
            if OWNED_PPP_ON_PCP[index(i)].test(temp) {
                return Some(temp);
            }
            /* We have a neighbour that will draw it, bail out */
            if neighbour.track_config != TrackBits::TRACK_BIT_NONE {
                break;
            }
            // No neighbour, go looking for a better position
        }
    }
    None
}

/// Whether the bridge above a tile is so low that it leaves no place for a pylon or a wire.
fn is_low_bridge_above(world: &World<'_>, tile: TileIndex) -> bool {
    let height = world.get_bridge_height(world.get_northern_bridge_end(tile));
    height <= world.tile_max_z(tile) + 1
}

/// The base sprite of the tile, and that of the upper half of a tile with a halftile slope.
fn get_halftile_bases(
    halftile_corner: Corner,
    get_base: impl Fn(TileContext) -> SpriteID,
) -> (SpriteID, SpriteID) {
    let normal = get_base(TileContext::TCX_NORMAL);
    let halftile = if halftile_corner == Corner::CORNER_INVALID {
        normal
    } else {
        get_base(TileContext::TCX_UPPER_HALFTILE)
    };
    (normal, halftile)
}

/// `DrawRailCatenaryRailway`: draws wires and, if required, pylons on a given tile.
fn draw_rail_catenary_railway(world: &World<'_>, ti: &TileInfo) {
    // Note that ti.tileh has already been adjusted for Foundations
    let mut tileh = ti.tileh;

    /* Half tile slopes coincide only with horizontal/vertical track.
     * Faking a flat slope results in the correct sprites on positions. */
    let mut halftile_corner = Corner::CORNER_INVALID;
    if is_halftile_slope(tileh) {
        halftile_corner = get_halftile_slope_corner(tileh);
        tileh = Slope::SLOPE_FLAT;
    }

    let mut override_pcp = DiagDirections::EMPTY;

    /* Find which rail bits are present, and select the override points.
     * We don't draw a pylon:
     * 1) INSIDE a tunnel (we wouldn't see it anyway)
     * 2) on the "far" end of a bridge head (the one that connects to bridge middle),
     *    because that one is drawn on the bridge. Exception is for length 0 bridges
     *    which have no middle tiles */
    let track_config = get_rail_track_bits_universal(world, ti.tile, Some(&mut override_pcp));
    let wire_config = mask_wire_bits(world, ti.tile, track_config);
    let home = TrackTile::new(
        track_config,
        wire_config,
        adjust_tileh(world, ti.tile, tileh),
    );

    let pcp_status = draw_pylons(world, ti, &home, halftile_corner, override_pcp);

    // The wire above the tunnel is drawn together with the tunnel-roof (see
    // `draw_rail_catenary_on_tunnel`)
    if world.is_tunnel_tile(ti.tile) {
        return;
    }

    /* Don't draw a wire under a low bridge */
    if world.is_bridge_above(ti.tile)
        && !is_transparency_set(TransparencyOption::TO_BRIDGES)
        && is_low_bridge_above(world, ti.tile)
    {
        return;
    }

    /* Don't draw a wire if the station tile does not want any */
    if world.is_rail_station_tile(ti.tile) && !world.can_station_tile_have_wires(ti.tile) {
        return;
    }

    /* Drawing of pylons is finished, now draw the wires */
    draw_wires(world, ti, &home, halftile_corner, pcp_status);
}

/// Draw the pylons of a tile, but none at the PCPs in `override_pcp`. Returns the PCPs that have a
/// pylon, of whichever tile.
fn draw_pylons(
    world: &World<'_>,
    ti: &TileInfo,
    home: &TrackTile,
    halftile_corner: Corner,
    mut override_pcp: DiagDirections,
) -> DiagDirections {
    static EDGE_CORNERS: [[Corner; 2]; 4] = [
        [Corner::CORNER_N, Corner::CORNER_E], // DIAGDIR_NE
        [Corner::CORNER_S, Corner::CORNER_E], // DIAGDIR_SE
        [Corner::CORNER_S, Corner::CORNER_W], // DIAGDIR_SW
        [Corner::CORNER_N, Corner::CORNER_W], // DIAGDIR_NW
    ];

    let tlg = get_tile_location_group(world, ti.tile);
    let mut pcp_status = DiagDirections::EMPTY;

    let (pylon_normal, pylon_halftile) = get_halftile_bases(halftile_corner, |context| {
        get_pylon_base(world, ti.tile, context)
    });

    for i in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
        let pylon_base = if EDGE_CORNERS[index(i)].contains(&halftile_corner) {
            pylon_halftile
        } else {
            pylon_normal
        };
        let neighbour_tile = ti.tile + world.dimensions.tile_offs_by_diag_dir(i);
        let elevation = get_pcp_elevation(world, ti.tile, i);
        let neighbour = TrackTile::of_neighbour(world, neighbour_tile, i, elevation);

        let is_far_ramp = world.is_bridge_tile(neighbour_tile)
            && world.get_tunnel_bridge_direction(neighbour_tile) == reverse_diag_dir(i);
        let mut points = find_pylon_points(i, home, &neighbour, is_far_ramp);

        /* If we have a straight (and level) track, we want a pylon only every 2 tiles
         * Delete the PCP if this is the case.
         * Level means that the slope is the same, or the track is flat */
        if (home.tileh == neighbour.tileh || (home.is_flat && neighbour.is_flat))
            && IGNORED_PCP
                .iter()
                .any(|group| points.preferred == group[usize::from(tlg.to_underlying())][index(i)])
        {
            points.is_used = false;
        }
        if points.is_used {
            pcp_status = pcp_status.with(DiagDirections::from_element(i));
        }

        /* Now decide where we draw our pylons. First try the preferred PPPs, but they may not exist.
         * In that case, we try the any of the allowed ones. if they don't exist either, don't draw
         * anything. Note that the preferred PPPs still contain the end-of-line markers.
         * Remove those (simply by ANDing with allowed, since these markers are never allowed) */
        let mut allowed = points.allowed;
        if allowed.any(points.preferred) {
            allowed &= points.preferred;
        }

        if world.is_bridge_above(ti.tile) {
            let bridgetrack = if world.get_bridge_axis(ti.tile) == Axis::AXIS_X {
                Track::TRACK_X
            } else {
                Track::TRACK_Y
            };

            if is_low_bridge_above(world, ti.tile)
                && PCP_POSITIONS[usize::from(bridgetrack.to_underlying())].contains(&i)
            {
                override_pcp = override_pcp.with(DiagDirections::from_element(i));
            }
        }

        if points.is_used
            && !override_pcp.test(i)
            && (!world.is_rail_station_tile(ti.tile) || world.can_station_tile_have_pylons(ti.tile))
            && let Some(place) = find_pylon_place(i, tlg, allowed, &neighbour)
        {
            add_pylon(pylon_base, ti, i, place, elevation);
        }
    }
    pcp_status
}

/// Draw the wires of a tile between the PCPs in `pcp_status`.
fn draw_wires(
    world: &World<'_>,
    ti: &TileInfo,
    home: &TrackTile,
    halftile_corner: Corner,
    pcp_status: DiagDirections,
) {
    let (wire_normal, wire_halftile) = get_halftile_bases(halftile_corner, |context| {
        get_wire_base(world, ti.tile, context)
    });
    let halftile_track = match halftile_corner {
        Corner::CORNER_W => Track::TRACK_LEFT,
        Corner::CORNER_S => Track::TRACK_LOWER,
        Corner::CORNER_E => Track::TRACK_RIGHT,
        Corner::CORNER_N => Track::TRACK_UPPER,
        _ => Track::INVALID_TRACK,
    };

    // tileh for the slopes, 0 otherwise
    let tileh = home.tileh.to_underlying();
    let tileh_selector = if tileh.is_multiple_of(3) {
        tileh / 3
    } else {
        0
    };

    for t in set_track_bit_iterator(home.wire_config) {
        let wire_base = if t == halftile_track {
            wire_halftile
        } else {
            wire_normal
        };
        let track = usize::from(t.to_underlying());
        let [first, second] = PCP_POSITIONS[track].map(|pcp| u8::from(pcp_status.test(pcp)));
        let pcp_config = first + (second << 1);

        // We have a pylon on neither end of the wire, that doesn't work (since we have no sprites
        // for that)
        native_assert!(pcp_config != 0);
        native_assert!(!is_steep_slope(home.tileh));
        let wire = RAIL_WIRES[usize::from(tileh_selector)][track][usize::from(pcp_config)];
        let sss = &RAIL_CATENARY_SPRITE_DATA[usize::from(wire.to_underlying())];

        /*
         * The "wire"-sprite position is inside the tile, i.e. 0 <= sss->?_offset < TILE_SIZE.
         * Therefore it is safe to use GetSlopePixelZ() for the elevation.
         * Also note that the result of GetSlopePixelZ() is very special for bridge-ramps, so we
         * round the result up or down to the nearest full height change.
         */
        let slope_z = get_track_pixel_z(
            world,
            ti.x.wrapping_add(sss.bounds.origin.x.into()),
            ti.y.wrapping_add(sss.bounds.origin.y.into()),
        );
        add_wire(wire_base, sss, ti, slope_z.wrapping_add(4) / 8 * 8);
    }
}

/// `DrawRailCatenaryOnBridge`: draws the wires and pylons over a tile of a bridge's span.
///
/// `DrawTile_TunnelBridge` calls this function to draw the wires on the bridge.
#[inline(never)] // Callgrind names it.
fn draw_rail_catenary_on_bridge(world: &World<'_>, ti: &TileInfo) {
    let end = world.get_southern_bridge_end(ti.tile);
    let start = world.get_other_bridge_end(end);

    let length = get_tunnel_bridge_length(world.dimensions, start, end);
    let num = get_tunnel_bridge_length(world.dimensions, ti.tile, start) + 1;

    let along_x = world.get_bridge_axis(ti.tile) == Axis::AXIS_X;
    let tlg = get_tile_location_group(world, ti.tile);

    let wire = |x_wire: RailCatenarySprite, y_wire: RailCatenarySprite| {
        let wire = if along_x { x_wire } else { y_wire };
        usize::from(wire.to_underlying())
    };
    let sss = if !length.is_multiple_of(2) && num == length {
        /* Draw the "short" wire on the southern end of the bridge
         * only needed if the length of the bridge is odd */
        wire(
            RailCatenarySprite::WIRE_X_FLAT_BOTH,
            RailCatenarySprite::WIRE_Y_FLAT_BOTH,
        )
    } else if num.is_multiple_of(2) {
        /* Draw "long" wires on all other tiles of the bridge (one pylon every two tiles) */
        wire(
            RailCatenarySprite::WIRE_X_FLAT_SW,
            RailCatenarySprite::WIRE_Y_FLAT_SE,
        )
    } else {
        wire(
            RailCatenarySprite::WIRE_X_FLAT_NE,
            RailCatenarySprite::WIRE_Y_FLAT_NW,
        )
    };

    let height = world.get_bridge_pixel_height(end);

    let wire_base = get_wire_base(world, end, TileContext::TCX_ON_BRIDGE);

    add_wire(wire_base, &RAIL_CATENARY_SPRITE_DATA[sss], ti, height);

    let pylon_base = get_pylon_base(world, end, TileContext::TCX_ON_BRIDGE);

    let draw_pylon = |edge_x: DiagDirection, edge_y: DiagDirection| {
        let (edge, mut place, tlg_bit) = if along_x {
            (edge_x, Direction::DIR_NW, 0)
        } else {
            (edge_y, Direction::DIR_NE, 1)
        };
        if has_bit(tlg.to_underlying(), tlg_bit) {
            place = reverse_dir(place);
        }
        add_pylon(pylon_base, ti, edge, place, height);
    };

    /* Finished with wires, draw pylons
     * every other tile needs a pylon on the northern end */
    if !num.is_multiple_of(2) {
        draw_pylon(DiagDirection::DIAGDIR_NE, DiagDirection::DIAGDIR_NW);
    }

    /* need a pylon on the southern end of the bridge */
    if num == length {
        draw_pylon(DiagDirection::DIAGDIR_SW, DiagDirection::DIAGDIR_SE);
    }
}

/// `DrawRailCatenary`: draws overhead wires and pylons for electric railways on the tile being
/// drawn. See [`draw_rail_catenary_railway`].
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_rail_catenary(world: &World<'_>, ti: &TileInfo) {
    match world.kind(ti.tile) {
        TileType::MP_RAILWAY if world.is_rail_depot(ti.tile) => {
            let dir = world.get_rail_depot_direction(ti.tile);
            let sss = &RAIL_CATENARY_SPRITE_DATA_DEPOT[index(dir)];

            let wire_base = get_wire_base(world, ti.tile, TileContext::TCX_NORMAL);

            /* This wire is not visible with the default depot sprites */
            add_wire(wire_base, sss, ti, world.tile_max_pixel_z(ti.tile));
        }

        TileType::MP_RAILWAY
        | TileType::MP_TUNNELBRIDGE
        | TileType::MP_ROAD
        | TileType::MP_STATION => draw_rail_catenary_railway(world, ti),

        _ => {}
    }
}

/// `DrawRailCatenary`, for the C++ drawing.
///
/// # Safety
/// `ti` is the caller's tile. It may be `_cur_ti`, to which no reference is formed.
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_rail_catenary(ti: *const TileInfo) {
    // SAFETY: This function's contract.
    let ti = unsafe { ti.read() };
    draw_rail_catenary(&World::new(shared()), &ti);
}

/// `DrawRailCatenaryOnTunnel`, for the C++ drawing.
///
/// # Safety
/// As [`openttd_rust_draw_rail_catenary`].
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_rail_catenary_on_tunnel(ti: *const TileInfo) {
    // SAFETY: This function's contract.
    let ti = unsafe { ti.read() };
    draw_rail_catenary_on_tunnel(&World::new(shared()), &ti);
}

/// `DrawRailCatenaryOnBridge`, for the C++ drawing.
///
/// # Safety
/// As [`openttd_rust_draw_rail_catenary`].
#[expect(unsafe_code, reason = "a C ABI export that reads the caller's tile")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_rail_catenary_on_bridge(ti: *const TileInfo) {
    // SAFETY: This function's contract.
    let ti = unsafe { ti.read() };
    draw_rail_catenary_on_bridge(&World::new(shared()), &ti);
}

#[cfg(test)]
mod tests;
