/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build tunnels (`script_tunnel.cpp`): the tunnel tile queries, the
//! other tunnel end, the `BuildTunnel` preconditions and the road pieces connecting a built
//! road tunnel. The module contract is `script_tile.rs`'s.

use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
use crate::map_func::World;
use crate::road_type::RoadBits;
use crate::script_error::enforce_precondition;
use crate::script_host::{self, Services};
use crate::script_vehicle::VehicleType;
use crate::tile_type::TileIndex;

/// `ScriptTunnel::IsTunnelTile`: check whether the tile is an entrance to a tunnel.
pub(crate) fn is_tunnel_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }
    w.is_tunnel_tile(tile)
}

/// `ScriptTunnel::GetOtherTunnelEnd`: get the tile that exits on the other end of a (would
/// be) tunnel starting at tile.
pub(crate) fn get_other_tunnel_end(w: &World<'_>, mut tile: TileIndex) -> TileIndex {
    if !w.is_valid_tile(tile) {
        return TileIndex::INVALID;
    }

    /* If it's a tunnel already, take the easy way out! */
    if is_tunnel_tile(w, tile) {
        return w.get_other_tunnel_end(tile);
    }

    let (start_tileh, start_z) = w.tile_slope_z(tile);
    let direction = crate::slope_func::get_inclined_slope_direction(start_tileh);
    if direction == DiagDirection::INVALID_DIAGDIR {
        return TileIndex::INVALID;
    }

    let delta = w
        .dimensions
        .tile_offs_by_diag_dir(direction, crate::map_func::native_check);
    loop {
        tile += delta;
        if !w.is_valid_tile(tile) {
            return TileIndex::INVALID;
        }

        let (_, end_z) = w.tile_slope_z(tile);
        if start_z == end_z {
            break;
        }
    }

    tile
}

/// `ScriptTunnel::BuildTunnel`'s preconditions after the native mode check.
pub(crate) fn build_tunnel(w: &World<'_>, vehicle_type: VehicleType, start: TileIndex) -> bool {
    if !enforce_precondition(w.is_valid_tile(start)) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type == VehicleType::VT_RAIL || vehicle_type == VehicleType::VT_ROAD,
    ) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type != VehicleType::VT_RAIL
            || crate::script_rail::is_rail_type_available(
                w.shared,
                crate::script_rail::get_current_rail_type(),
            ),
    ) {
        return false;
    }
    if !enforce_precondition(
        vehicle_type != VehicleType::VT_ROAD
            || crate::script_road::is_road_type_available(
                w.shared,
                crate::script_road::get_current_road_type(),
            ),
    ) {
        return false;
    }
    enforce_precondition(
        crate::script_companymode::is_valid(w.shared) || vehicle_type == VehicleType::VT_ROAD,
    )
}

/// `ScriptTunnel::_BuildTunnelRoad1`'s arguments after the native mode check: build the piece
/// of road on the 'start' side of the tunnel. Returns the tile the command takes and writes
/// its road bits.
pub(crate) fn _build_tunnel_road1(
    w: &World<'_>,
    end: TileIndex,
    road_bits: &mut RoadBits,
) -> TileIndex {
    /* Build the piece of road on the 'start' side of the tunnel */
    let check = |ok| w.check(ok);
    let start = get_other_tunnel_end(w, end);

    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1, check);

    *road_bits = crate::road_func::diag_dir_to_road_bits(dir_2, check);
    start + w.dimensions.tile_offs_by_diag_dir(dir_1, check)
}

/// `ScriptTunnel::_BuildTunnelRoad2`'s arguments after the native mode check: build the piece
/// of road on the 'end' side of the tunnel. Returns the tile the command takes and writes its
/// road bits.
pub(crate) fn _build_tunnel_road2(
    w: &World<'_>,
    end: TileIndex,
    road_bits: &mut RoadBits,
) -> TileIndex {
    /* Build the piece of road on the 'end' side of the tunnel */
    let check = |ok| w.check(ok);
    let start = get_other_tunnel_end(w, end);

    let dir_1 = w.dimensions.diagdir_between_tiles(end, start);
    let dir_2 = reverse_diag_dir(dir_1, check);

    *road_bits = crate::road_func::diag_dir_to_road_bits(dir_1, check);
    end + w.dimensions.tile_offs_by_diag_dir(dir_2, check)
}

// The exports below are the native `ScriptTunnel` facade's shims: each builds the entry's
// `World` and calls the body. `script_tunnel.hpp` and `script_tunnel.cpp` pass tiles and
// script enums as their base integers and read the results back the same way.

/// `ScriptTunnel::IsTunnelTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_is_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_tunnel_tile(&script_host::world(s), tile))
}

/// `ScriptTunnel::GetOtherTunnelEnd`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_other_end(s: &Services, tile: TileIndex) -> u32 {
    get_other_tunnel_end(&script_host::world(s), tile).base()
}

/// `ScriptTunnel::BuildTunnel`'s preconditions, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_build(
    s: &Services,
    vehicle_type: VehicleType,
    start: TileIndex,
) -> u8 {
    u8::from(build_tunnel(&script_host::world(s), vehicle_type, start))
}

/// `ScriptTunnel::_BuildTunnelRoad1`'s tile, with its road bits written in place.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildTunnelRoad1`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_build_tunnel_road1(
    s: &Services,
    end: TileIndex,
    road_bits: &mut RoadBits,
) -> u32 {
    _build_tunnel_road1(&script_host::world(s), end, road_bits).base()
}

/// `ScriptTunnel::_BuildTunnelRoad2`'s tile, with its road bits written in place.
#[allow(unsafe_code, reason = "the native facade's export")]
#[allow(
    clippy::used_underscore_items,
    reason = "the original's `_BuildTunnelRoad2`"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tunnel_build_tunnel_road2(
    s: &Services,
    end: TileIndex,
    road_bits: &mut RoadBits,
) -> u32 {
    _build_tunnel_road2(&script_host::world(s), end, road_bits).base()
}
