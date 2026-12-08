/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions that have tunnels and bridges in common (`tunnelbridge_map.h`), as `World`
//! methods over the shared map descriptor.
//!
//! Each reader reads its field in place at the original's observation point and keeps the
//! original's assertions through `World::assert_with`, so that the read runs only where the
//! native build asserts. `GetTunnelBridgeTransportType` keeps its body as a function over
//! `TileTypeAccess` for the readers that probe it there, where `None` is a failed precondition.
//! The `_raw` methods at the end keep integer signatures for files no pass has finished. The
//! setters stay typed map services.
use crate::bitmath_func::{gb_u8, has_bit};
use crate::direction_type::DiagDirection;
use crate::map_func::{TileTypeAccess, World};
use crate::tile_type::{TileIndex, TileType};
use crate::track_func::diag_dir_to_diag_track_bits;
use crate::track_type::TrackBits;
use crate::transport_type::TransportType;

/// `GetTunnelBridgeTransportType`: tunnel: get the transport type of the tunnel (road or rail);
/// bridge: get the transport type of the bridge's ramp.
#[inline]
pub(crate) fn get_tunnel_bridge_transport_type(
    m: &TileTypeAccess,
    t: TileIndex,
) -> Option<TransportType> {
    let fields = m.require_type(t, TileType::MP_TUNNELBRIDGE)?;
    Some(TransportType(gb_u8(fields.m5(), 2, 2)))
}

impl World<'_> {
    /// `GetTunnelBridgeDirection`: get the direction pointing to the other end.
    ///
    /// Tunnel: get the direction facing into the tunnel.
    /// Bridge: get the direction pointing onto the bridge.
    #[inline]
    pub(crate) fn get_tunnel_bridge_direction(&self, t: TileIndex) -> DiagDirection {
        self.assert_with(|| self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        DiagDirection(gb_u8(Self::byte(self.types.m5(t)), 0, 2))
    }

    /// `GetTunnelBridgeTransportType`: tunnel: get the transport type of the tunnel (road or
    /// rail); bridge: get the transport type of the bridge's ramp.
    #[inline]
    pub(crate) fn get_tunnel_bridge_transport_type(&self, t: TileIndex) -> TransportType {
        self.asserted(|m| get_tunnel_bridge_transport_type(m, t))
    }

    /// `GetOtherTunnelBridgeEnd`: determines type of the wormhole and returns its other end.
    pub(crate) fn get_other_tunnel_bridge_end(&self, t: TileIndex) -> TileIndex {
        self.assert_with(|| self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        if self.is_tunnel(t) {
            self.get_other_tunnel_end(t)
        } else {
            self.get_other_bridge_end(t)
        }
    }

    /// `HasTunnelBridgeReservation`: get the reservation state of the rail tunnel/bridge.
    #[inline]
    pub(crate) fn has_tunnel_bridge_reservation(&self, t: TileIndex) -> bool {
        self.assert_with(|| self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        self.assert_with(|| {
            self.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL
        });
        has_bit(Self::byte(self.types.m5(t)), 4)
    }

    /// `GetTunnelBridgeReservationTrackBits`: get the reserved track bits for a rail
    /// tunnel/bridge.
    #[inline]
    pub(crate) fn get_tunnel_bridge_reservation_track_bits(&self, t: TileIndex) -> TrackBits {
        if self.has_tunnel_bridge_reservation(t) {
            diag_dir_to_diag_track_bits(self.get_tunnel_bridge_direction(t), |ok| self.check(ok))
        } else {
            TrackBits::TRACK_BIT_NONE
        }
    }

    /// Raw adapter: `GetTunnelBridgeDirection` over a tile index.
    #[inline]
    pub(crate) fn get_tunnel_bridge_direction_raw(&self, t: u32) -> u8 {
        self.get_tunnel_bridge_direction(TileIndex(t)).0
    }

    /// Raw adapter: `GetOtherTunnelBridgeEnd` over a tile index.
    pub(crate) fn get_other_tunnel_bridge_end_raw(&self, t: u32) -> u32 {
        self.get_other_tunnel_bridge_end(TileIndex(t)).0
    }

    /// Raw adapter: `HasTunnelBridgeReservation` over a tile index.
    #[inline]
    pub(crate) fn has_tunnel_bridge_reservation_raw(&self, t: u32) -> bool {
        self.has_tunnel_bridge_reservation(TileIndex(t))
    }

    /// Raw adapter: `GetTunnelBridgeTransportType` over a tile index.
    #[inline]
    pub(crate) fn get_tunnel_bridge_transport_type_raw(&self, t: u32) -> u8 {
        self.get_tunnel_bridge_transport_type(TileIndex(t)).0
    }
}
