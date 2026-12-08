/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Map accessors for tunnels (`tunnel_map.h` and `tunnel_map.cpp`), as `World` methods over the
//! shared map descriptor.
//!
//! Each reader reads its field in place at the original's observation point and keeps the
//! original's assertions through `World::assert_with`, so that the read runs only where the
//! native build asserts. The tunnel makers stay typed map services.
use crate::bitmath_func::has_bit;
use crate::direction_func::reverse_diag_dir;
use crate::map_func::World;
use crate::tile_type::{TileIndex, TileType};

impl World<'_> {
    /// `IsTunnel`: is this a tunnel (entrance)?
    #[inline]
    pub(crate) fn is_tunnel(&self, t: TileIndex) -> bool {
        self.assert_with(|| self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        !has_bit(Self::byte(self.types.m5(t)), 7)
    }

    /// `IsTunnelTile`: is this a tunnel (entrance)?
    #[inline]
    pub(crate) fn is_tunnel_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_TUNNELBRIDGE) && self.is_tunnel(t)
    }

    /// `GetOtherTunnelEnd`: gets the other end of the tunnel. Where a vehicle would reappear
    /// when it enters at the given tile.
    pub(crate) fn get_other_tunnel_end(&self, mut tile: TileIndex) -> TileIndex {
        let check = |ok| self.check(ok);
        let mut dir = self.get_tunnel_bridge_direction(tile);
        let delta = self.dimensions.tile_offs_by_diag_dir(dir, check);
        let z = self.tile_z(tile);

        dir = reverse_diag_dir(dir, check);
        loop {
            tile += delta;
            if self.is_tunnel_tile(tile)
                && self.get_tunnel_bridge_direction(tile) == dir
                && self.tile_z(tile) == z
            {
                return tile;
            }
        }
    }

    /// Raw adapter: `GetOtherTunnelEnd` over a tile index.
    pub(crate) fn get_other_tunnel_end_raw(&self, tile: u32) -> u32 {
        self.get_other_tunnel_end(TileIndex(tile)).0
    }
}
