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
//! native build asserts. The tunnel makers write their fields in place.
use crate::bitmath_func::{has_bit, sb_u8};
use crate::company_type::Owner;
use crate::direction_func::reverse_diag_dir;
use crate::direction_type::DiagDirection;
use crate::map_func::{Map, World};
use crate::rail_type::RailType;
use crate::road_type::{RoadTramType, RoadType};
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::transport_type::TransportType;

impl World<'_> {
    /// `IsTunnel`: is this a tunnel (entrance)?
    #[inline]
    pub(crate) fn is_tunnel(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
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
        let mut dir = self.get_tunnel_bridge_direction(tile);
        let delta = self.dimensions.tile_offs_by_diag_dir(dir);
        let z = self.tile_z(tile);

        dir = reverse_diag_dir(dir);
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

    /// `IsTunnelInWayDir`: is there a tunnel in the way in the given direction? Searches from
    /// `tile` on height `z`, starting in direction `dir`; true if and only if there is a
    /// tunnel.
    pub(crate) fn is_tunnel_in_way_dir(
        &self,
        mut tile: TileIndex,
        z: i32,
        dir: DiagDirection,
    ) -> bool {
        let delta = self.dimensions.tile_offs_by_diag_dir(dir);
        let mut height;

        loop {
            tile = tile - delta;
            if !self.is_valid_tile(tile) {
                return false;
            }
            height = self.tile_z(tile);
            if z >= height {
                break;
            }
        }

        z == height && self.is_tunnel_tile(tile) && self.get_tunnel_bridge_direction(tile) == dir
    }

    /// `IsTunnelInWay`: is there a tunnel in the way in any direction? Searches from `tile`
    /// on height `z`; true if and only if there is a tunnel.
    pub(crate) fn is_tunnel_in_way(&self, tile: TileIndex, z: i32) -> bool {
        let map = self.dimensions;
        self.is_tunnel_in_way_dir(
            tile,
            z,
            if map.tile_x(tile) > map.max_x() / 2 {
                DiagDirection::DIAGDIR_NE
            } else {
                DiagDirection::DIAGDIR_SW
            },
        ) || self.is_tunnel_in_way_dir(
            tile,
            z,
            if map.tile_y(tile) > Map::max_y(self.size_y()) / 2 {
                DiagDirection::DIAGDIR_NW
            } else {
                DiagDirection::DIAGDIR_SE
            },
        )
    }
}

impl World<'_> {
    /// The part of `MakeRoadTunnel` and `MakeRailTunnel` before the road or rail fields.
    fn make_tunnel(&self, t: TileIndex, o: Owner, d: DiagDirection, tt: TransportType) {
        self.set_tile_type(t, TileType::MP_TUNNELBRIDGE);
        self.set_tile_owner(t, o);
        let m = &self.types;
        let _ = (
            m.set_m2(t, 0),
            m.set_m3(t, 0),
            m.set_m4(t, 0),
            m.set_m5(t, tt.to_underlying() << 2 | d.to_underlying()),
        );
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }

    /// `MakeRoadTunnel`: makes a road tunnel entrance of the given owner, facing `d` out of
    /// the tunnel, with the road types used in the tunnel.
    pub(crate) fn make_road_tunnel(
        &self,
        t: TileIndex,
        o: Owner,
        d: DiagDirection,
        road_rt: RoadType,
        tram_rt: RoadType,
    ) {
        self.make_tunnel(t, o, d, TransportType::TRANSPORT_ROAD);
        self.set_road_owner(t, RoadTramType::RTT_ROAD, o);
        if o != Owner::OWNER_TOWN {
            self.set_road_owner(t, RoadTramType::RTT_TRAM, o);
        }
        self.set_road_types(t, road_rt, tram_rt);
    }

    /// `MakeRailTunnel`: makes a rail tunnel entrance of the given owner, facing `d` out of
    /// the tunnel, with the rail type used in the tunnel.
    pub(crate) fn make_rail_tunnel(&self, t: TileIndex, o: Owner, d: DiagDirection, r: RailType) {
        self.make_tunnel(t, o, d, TransportType::TRANSPORT_RAIL);
        self.set_rail_type(t, r);
    }
}

#[cfg(test)]
mod tests {
    use crate::direction_type::DiagDirection;
    use crate::map_func::fixture::TestMap;
    use crate::tile_type::TileIndex;

    /// Tile (x, y) of the 8x8 fixture map.
    const fn xy(x: u32, y: u32) -> TileIndex {
        TileIndex::from_base(y * 8 + x)
    }

    /// An 8x8 map whose column 0 is void, with two rail tunnels along the X axis, each
    /// encoded as `MakeRailTunnel` writes it (type byte `MP_TUNNELBRIDGE << 4`, m5 the
    /// direction into the tunnel, with NE 0 and SW 2):
    /// - tunnel A on row 1 from (1, 1), facing `DIAGDIR_SW`, to (6, 1), facing `DIAGDIR_NE`,
    ///   both at height 1, under a hill at height 2 from (2, 1) to (5, 1);
    /// - tunnel B on row 5 from (1, 5), facing `DIAGDIR_SW`, to (3, 5), facing `DIAGDIR_NE`,
    ///   at height 1 under the one hill tile (2, 5), with (4, 5) flat at height 1;
    /// - tunnel C along Y from (5, 3), facing `DIAGDIR_SE`, to (5, 5), facing `DIAGDIR_NW`,
    ///   both at height 1, under the one hill tile (5, 4) at height 2.
    ///
    /// A tile's height is the lowest of its corners, the tile's own height and those of the
    /// tiles one further in X and in Y, so rows 2 and 6 repeat rows 1 and 5.
    fn map() -> TestMap {
        let mut map = TestMap::new(3, 3);
        for index in 0..64 {
            map.set_height(TileIndex::from_base(index), 1);
        }
        for y in 0..8 {
            map.set_kind(xy(0, y), 0x60);
        }
        for y in [1, 2] {
            for x in 2..=6 {
                map.set_height(xy(x, y), 2);
            }
        }
        for y in [5, 6] {
            for x in 2..=3 {
                map.set_height(xy(x, y), 2);
            }
        }
        for y in [4, 5] {
            for x in 5..=6 {
                map.set_height(xy(x, y), 2);
            }
        }
        for (t, m5) in [
            (xy(1, 1), 0x02),
            (xy(6, 1), 0x00),
            (xy(1, 5), 0x02),
            (xy(3, 5), 0x00),
            (xy(5, 3), 0x01),
            (xy(5, 5), 0x03),
        ] {
            map.set_kind(t, 0x90);
            map.set_m5(t, m5);
        }
        map
    }

    /// `IsTunnelInWayDir` walks back from the tile against the search direction while the
    /// land is higher than the asked height, and finds a tunnel only where the walk stops on
    /// a portal at that height facing the search direction.
    #[test]
    fn tunnel_in_way_follows_the_search_direction() {
        let map = map();
        map.with_world(|w| {
            assert_eq!(w.tile_z(xy(1, 1)), 1);
            assert_eq!(w.tile_z(xy(4, 1)), 2);
            assert_eq!(w.tile_z(xy(6, 1)), 1);
            assert_eq!(w.tile_z(xy(2, 5)), 2);
            assert_eq!(w.tile_z(xy(4, 5)), 1);
            // Tunnel A's portal on either side of a tile under the hill.
            assert!(w.is_tunnel_in_way_dir(xy(4, 1), 1, DiagDirection::DIAGDIR_SW));
            assert!(w.is_tunnel_in_way_dir(xy(3, 1), 1, DiagDirection::DIAGDIR_NE));
            // Tunnel B's far portal, at the asked height but facing back against the search.
            assert!(!w.is_tunnel_in_way_dir(xy(4, 5), 1, DiagDirection::DIAGDIR_SW));
            // Tunnel A lies below the asked height: the walk stops on the hill.
            assert!(!w.is_tunnel_in_way_dir(xy(4, 1), 2, DiagDirection::DIAGDIR_SW));
            // Tunnel B ends before the tile: the walk stops on flat land at its height.
            assert!(!w.is_tunnel_in_way_dir(xy(5, 5), 1, DiagDirection::DIAGDIR_SW));
            // Below every tile of row 1, the walk reaches the void column of the map edge.
            assert!(!w.is_tunnel_in_way_dir(xy(4, 1), 0, DiagDirection::DIAGDIR_SW));
            // `IsTunnelInWay` searches X away from the nearer map half, then Y: from (4, 1) east
            // of the middle it walks to tunnel A's far portal; from (4, 5) it meets flat land.
            assert!(w.is_tunnel_in_way(xy(4, 1), 1));
            assert!(!w.is_tunnel_in_way(xy(4, 5), 1));
            // From (5, 4) above tunnel C, the X search meets flat land at (6, 4) and only the Y
            // search finds a portal, tunnel C's at (5, 5).
            assert_eq!(w.tile_z(xy(5, 3)), 1);
            assert_eq!(w.tile_z(xy(5, 4)), 2);
            assert_eq!(w.tile_z(xy(5, 5)), 1);
            assert!(!w.is_tunnel_in_way_dir(xy(5, 4), 1, DiagDirection::DIAGDIR_NE));
            assert!(w.is_tunnel_in_way_dir(xy(5, 4), 1, DiagDirection::DIAGDIR_NW));
            assert!(w.is_tunnel_in_way(xy(5, 4), 1));
        });
    }
}
