/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Map accessors for bridges (`bridge_map.h` and `bridge_map.cpp`), as `World` methods over
//! the shared map descriptor.
//!
//! Each reader reads its field in place at the original's observation point and keeps the
//! original's assertions through `World::assert_with`, so that the read runs only where the
//! native build asserts. The `_raw` methods at the end keep integer signatures for files no
//! pass has finished. The bridge-middle setters and the ramp makers stay typed map services.
//! The export at the end serves `bridge_map.cpp`; the shared service table it takes is the
//! immutable process-lifetime table the native facade supplies.
use crate::bitmath_func::{gb, gb_u8, has_bit};
use crate::bridge::get_bridge_foundation;
use crate::bridge_type::BridgeType;
use crate::direction_func::{axis_to_diag_dir, diag_dir_to_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::{TileTypeAccess, World};
use crate::services::Services;
use crate::tile_type::{TILE_HEIGHT, TileIndex, TileType};

/// `IsBridgeAbove` over a tile whose range the caller's accessor checks.
fn is_bridge_above(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(gb_u8(m.kind(t)?, 2, 2) != 0)
}

impl World<'_> {
    /// `IsBridge`: checks if this is a bridge, instead of a tunnel.
    #[inline]
    pub(crate) fn is_bridge(&self, t: TileIndex) -> bool {
        self.assert_with(|| self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        has_bit(Self::byte(self.types.m5(t)), 7)
    }

    /// `IsBridgeTile`: checks if there is a bridge on this tile.
    #[inline]
    pub(crate) fn is_bridge_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_TUNNELBRIDGE) && self.is_bridge(t)
    }

    /// `IsBridgeAbove`: checks if a bridge is set above the ground of this tile.
    #[inline]
    pub(crate) fn is_bridge_above(&self, t: TileIndex) -> bool {
        self.asserted(|m| is_bridge_above(m, t))
    }

    /// `GetBridgeType`: determines the type of bridge on a tile.
    #[inline]
    pub(crate) fn get_bridge_type(&self, t: TileIndex) -> BridgeType {
        self.assert_with(|| self.is_bridge_tile(t));
        gb(u32::from(Self::byte(self.types.m6(t))), 2, 4)
    }

    /// `GetBridgeAxis`: get the axis of the bridge that goes over the tile. Not the axis or the
    /// ramp.
    #[inline]
    pub(crate) fn get_bridge_axis(&self, t: TileIndex) -> Axis {
        self.assert_with(|| self.is_bridge_above(t));
        Axis(gb_u8(Self::byte(self.types.kind(t)), 2, 2).wrapping_sub(1))
    }

    /// `GetBridgeEnd`: finds the end of a bridge in the specified direction starting at a
    /// middle tile.
    fn get_bridge_end(&self, mut tile: TileIndex, mut dir: DiagDirection) -> TileIndex {
        let check = |ok| self.check(ok);
        let delta = self.dimensions.tile_offs_by_diag_dir(dir, check);
        dir = reverse_diag_dir(dir, check);
        loop {
            tile += delta;
            if self.is_bridge_tile(tile) && self.get_tunnel_bridge_direction(tile) == dir {
                return tile;
            }
        }
    }

    /// `GetNorthernBridgeEnd`: finds the northern end of a bridge starting at a middle tile.
    pub(crate) fn get_northern_bridge_end(&self, t: TileIndex) -> TileIndex {
        let check = |ok| self.check(ok);
        self.get_bridge_end(
            t,
            reverse_diag_dir(axis_to_diag_dir(self.get_bridge_axis(t), check), check),
        )
    }

    /// `GetSouthernBridgeEnd`: finds the southern end of a bridge starting at a middle tile.
    pub(crate) fn get_southern_bridge_end(&self, t: TileIndex) -> TileIndex {
        self.get_bridge_end(
            t,
            axis_to_diag_dir(self.get_bridge_axis(t), |ok| self.check(ok)),
        )
    }

    /// `GetOtherBridgeEnd`: starting at one bridge end finds the other bridge end.
    pub(crate) fn get_other_bridge_end(&self, tile: TileIndex) -> TileIndex {
        self.assert_with(|| self.is_bridge_tile(tile));
        self.get_bridge_end(tile, self.get_tunnel_bridge_direction(tile))
    }

    /// `GetBridgeHeight`: get the height ('z') of a bridge.
    pub(crate) fn get_bridge_height(&self, t: TileIndex) -> i32 {
        let (tileh, h) = self.tile_slope_z(t);
        let f = get_bridge_foundation(
            tileh,
            diag_dir_to_axis(self.get_tunnel_bridge_direction(t), |ok| self.check(ok)),
        );

        /* one height level extra for the ramp */
        h.wrapping_add(1)
            .wrapping_add((self.shared.apply_foundation)(f, tileh).z)
    }

    /// `GetBridgePixelHeight`: get the height ('z') of a bridge in pixels.
    #[inline]
    pub(crate) fn get_bridge_pixel_height(&self, tile: TileIndex) -> i32 {
        self.get_bridge_height(tile)
            .wrapping_mul(TILE_HEIGHT.cast_signed())
    }
}

impl World<'_> {
    /// Raw adapter: `IsBridgeTile` over a tile index.
    #[inline]
    pub(crate) fn is_bridge_tile_raw(&self, t: u32) -> bool {
        self.is_bridge_tile(TileIndex(t))
    }

    /// Raw adapter: `GetBridgeAxis` over a tile index.
    #[inline]
    pub(crate) fn get_bridge_axis_raw(&self, t: u32) -> u8 {
        self.get_bridge_axis(TileIndex(t)).0
    }

    /// Raw adapter: `GetNorthernBridgeEnd` over a tile index.
    pub(crate) fn get_northern_bridge_end_raw(&self, t: u32) -> u32 {
        self.get_northern_bridge_end(TileIndex(t)).0
    }

    /// Raw adapter: `GetOtherBridgeEnd` over a tile index.
    pub(crate) fn get_other_bridge_end_raw(&self, tile: u32) -> u32 {
        self.get_other_bridge_end(TileIndex(tile)).0
    }
}

/// `GetBridgeHeight` for `bridge_map.cpp`.
/// # Safety
/// `s` is the native facade's immutable process-lifetime shared table, and the caller holds
/// the map in place as a game-loop entry does.
#[allow(
    unsafe_code,
    reason = "the export's #[unsafe(no_mangle)] and the table pointer it reads"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_bridge_height(s: *const Services, tile: u32) -> i32 {
    // SAFETY: `s` is the canonical immutable table from the native facade.
    World::new(unsafe { &*s }).get_bridge_height(TileIndex(tile))
}
