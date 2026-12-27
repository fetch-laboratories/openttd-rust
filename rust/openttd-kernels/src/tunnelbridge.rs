/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Header file for things common for tunnels and bridges (`tunnelbridge.h`).
use crate::company_type::Owner;
use crate::direction_type::DiagDirection;
use crate::map_func::{Map, World};
use crate::services::Services;
use crate::tile_type::TileIndex;
use crate::viewport::{mark_tile_dirty_by_tile, mark_tile_dirty_with_bridge};

/// `MarkBridgeDirty(begin, end, direction, bridge_height)`: mark bridge tiles dirty. The
/// bridge does not need to exist, everything is passed via parameters. `begin` is the start
/// tile, `end` the end tile, `direction` the direction from `begin` to `end` and
/// `bridge_height` the bridge height level.
pub(crate) fn mark_bridge_dirty_between(
    s: &Services,
    begin: TileIndex,
    end: TileIndex,
    direction: DiagDirection,
    bridge_height: u32,
) {
    let world = World::new(s);
    let delta = world.dimensions.tile_offs_by_diag_dir(direction);
    let mut t = begin;
    while t != end {
        mark_tile_dirty_with_bridge(
            s,
            t,
            bridge_height
                .wrapping_sub(crate::tile_map::tile_height_in(&world, t))
                .cast_signed(),
        );
        t += delta;
    }
    mark_tile_dirty_by_tile(s, end);
}

/// `MarkBridgeDirty(tile)`: mark the bridge tiles dirty, from the bridge head `tile`.
pub(crate) fn mark_bridge_dirty(s: &Services, tile: TileIndex) {
    let world = World::new(s);
    mark_bridge_dirty_between(
        s,
        tile,
        world.get_other_tunnel_bridge_end(tile),
        world.get_tunnel_bridge_direction(tile),
        world.get_bridge_height(tile).cast_unsigned(),
    );
}

/// `GetTunnelBridgeLength`: calculates the length of a tunnel or a bridge (without end tiles).
#[must_use]
pub fn get_tunnel_bridge_length(map: Map, begin: TileIndex, end: TileIndex) -> u32 {
    let x1 = map.tile_x(begin).cast_signed();
    let y1 = map.tile_y(begin).cast_signed();
    let x2 = map.tile_x(end).cast_signed();
    let y2 = map.tile_y(end).cast_signed();

    x2.wrapping_add(y2)
        .wrapping_sub(x1)
        .wrapping_sub(y1)
        .wrapping_abs()
        .wrapping_sub(1)
        .cast_unsigned()
}

/// `SetTunnelBridgeOwner`: sets the ownership of the bridge/tunnel ramps.
pub(crate) fn set_tunnel_bridge_owner(
    w: &crate::map_func::World<'_>,
    begin: TileIndex,
    end: TileIndex,
    owner: Owner,
) {
    w.set_tile_owner(begin, owner);
    w.set_tile_owner(end, owner);
}
