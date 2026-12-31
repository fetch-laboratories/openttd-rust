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
//! The setters write their bits in place.
use crate::bitmath_func::{gb_u8, has_bit};
use crate::direction_type::DiagDirection;
use crate::map_func::{TileTypeAccess, World};
use crate::services_assert::native_assert;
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
    Some(TransportType::from_underlying(gb_u8(fields.m5(), 2, 2)))
}

impl World<'_> {
    /// `GetTunnelBridgeDirection`: get the direction pointing to the other end.
    ///
    /// Tunnel: get the direction facing into the tunnel.
    /// Bridge: get the direction pointing onto the bridge.
    #[inline]
    pub(crate) fn get_tunnel_bridge_direction(&self, t: TileIndex) -> DiagDirection {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        DiagDirection::from_underlying(gb_u8(Self::byte(self.types.m5(t)), 0, 2))
    }

    /// `GetTunnelBridgeTransportType`: tunnel: get the transport type of the tunnel (road or
    /// rail); bridge: get the transport type of the bridge's ramp.
    #[inline]
    #[must_use]
    pub fn get_tunnel_bridge_transport_type(&self, t: TileIndex) -> TransportType {
        self.asserted(move |m| get_tunnel_bridge_transport_type(m, t))
    }

    /// `GetOtherTunnelBridgeEnd`: determines type of the wormhole and returns its other end.
    #[must_use]
    pub fn get_other_tunnel_bridge_end(&self, t: TileIndex) -> TileIndex {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        if self.is_tunnel(t) {
            self.get_other_tunnel_end(t)
        } else {
            self.get_other_bridge_end(t)
        }
    }

    /// `HasTunnelBridgeSnowOrDesert`: tunnel: is this tunnel entrance in a snowy or desert
    /// area? Bridge: does the bridge ramp lie in a snow or desert area?
    #[inline]
    pub(crate) fn has_tunnel_bridge_snow_or_desert(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        has_bit(Self::byte(self.types.m7(t)), 5)
    }

    /// `SetTunnelBridgeSnowOrDesert`: tunnel: places this tunnel entrance in a snowy or desert
    /// area, or takes it out of there. Bridge: sets whether the bridge ramp lies in a snow or
    /// desert area.
    #[inline]
    pub(crate) fn set_tunnel_bridge_snow_or_desert(&self, t: TileIndex, snow_or_desert: bool) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        let mut m7 = Self::byte(self.types.m7(t));
        crate::bitmath_func::sb_u8(&mut m7, 5, 1, u8::from(snow_or_desert));
        self.types.set_m7(t, m7);
    }

    /// `HasTunnelBridgeReservation`: get the reservation state of the rail tunnel/bridge.
    #[inline]
    pub(crate) fn has_tunnel_bridge_reservation(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        native_assert!(self.assertions() => self.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL);
        has_bit(Self::byte(self.types.m5(t)), 4)
    }

    /// `SetTunnelBridgeReservation`: set the reservation state of the rail tunnel/bridge.
    #[inline]
    pub(crate) fn set_tunnel_bridge_reservation(&self, t: TileIndex, b: bool) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        native_assert!(self.assertions() => self.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL);
        let mut m5 = Self::byte(self.types.m5(t));
        crate::bitmath_func::assign_bit8(&mut m5, 4, b);
        self.types.set_m5(t, m5);
    }

    /// `GetTunnelBridgeReservationTrackBits`: get the reserved track bits for a rail
    /// tunnel/bridge.
    #[inline]
    pub(crate) fn get_tunnel_bridge_reservation_track_bits(&self, t: TileIndex) -> TrackBits {
        if self.has_tunnel_bridge_reservation(t) {
            diag_dir_to_diag_track_bits(self.get_tunnel_bridge_direction(t))
        } else {
            TrackBits::TRACK_BIT_NONE
        }
    }
}
