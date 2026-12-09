/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Header file for things common for tunnels and bridges (`tunnelbridge.h`).
use crate::company_type::Owner;
use crate::map_func::Map;
use crate::services::Services;
use crate::tile_type::TileIndex;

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
    begin: TileIndex,
    end: TileIndex,
    owner: Owner,
    s: &Services,
) {
    (s.set_tile_owner)(begin.0, owner.0);
    (s.set_tile_owner)(end.0, owner.0);
}
