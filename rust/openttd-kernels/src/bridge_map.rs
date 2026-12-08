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

#[cfg(test)]
mod tests {
    use crate::direction_type::{Axis, DiagDirection};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::tile_type::{TileIndex, TileType};
    use std::cell::RefCell;

    thread_local! {
        static CHECKS: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn record_check(condition: bool) {
        CHECKS.with(|c| c.borrow_mut().push(condition));
    }
    /// The number of failed native assertions since the last call.
    fn failed_checks() -> usize {
        CHECKS.with(|c| {
            std::mem::take(&mut *c.borrow_mut())
                .iter()
                .filter(|ok| !**ok)
                .count()
        })
    }

    /// Tile (x, y) of the 8x8 fixture map.
    const fn xy(x: u32, y: u32) -> TileIndex {
        TileIndex(y * 8 + x)
    }

    /// An 8x8 map with two bridges, each with another bridge's ramp between a middle tile and
    /// its end, encoded as `MakeBridgeRamp` and `SetBridgeMiddle` write them:
    /// - an X bridge on row 2 from its northern ramp (1, 2), facing `DIAGDIR_SW`, to its
    ///   southern ramp (5, 2), facing `DIAGDIR_NE`, over (2, 2), (3, 2) and (4, 2); (3, 2) is a
    ///   ramp facing `DIAGDIR_NW`;
    /// - a Y bridge on column 6 from (6, 1), facing `DIAGDIR_SE`, to (6, 5), facing
    ///   `DIAGDIR_NW`, over (6, 2) to (6, 4); (6, 3) is a ramp facing `DIAGDIR_NE`.
    fn map() -> World<'static> {
        let mut base: Box<[BaseTileLayout]> = (0..64)
            .map(|_| BaseTileLayout {
                kind: TileType::MP_CLEAR.0 << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let mut ramp = |t: TileIndex, dir: DiagDirection| {
            // Bridge bit 7, transport 0 (rail) in bits 2..3, direction in bits 0..1.
            base[t.0 as usize].kind = TileType::MP_TUNNELBRIDGE.0 << 4;
            base[t.0 as usize].m5 = 1 << 7 | dir.0;
        };
        ramp(xy(1, 2), DiagDirection::DIAGDIR_SW);
        ramp(xy(3, 2), DiagDirection::DIAGDIR_NW);
        ramp(xy(5, 2), DiagDirection::DIAGDIR_NE);
        ramp(xy(6, 1), DiagDirection::DIAGDIR_SE);
        ramp(xy(6, 3), DiagDirection::DIAGDIR_NE);
        ramp(xy(6, 5), DiagDirection::DIAGDIR_NW);
        // `SetBridgeMiddle` sets bit 2 + axis of the tile's type byte.
        for x in 2..=4 {
            base[xy(x, 2).0 as usize].kind |= 1 << (2 + Axis::AXIS_X.0);
        }
        for y in 2..=4 {
            base[xy(6, y).0 as usize].kind |= 1 << (2 + Axis::AXIS_Y.0);
        }
        let extended: Box<[ExtendedTileLayout]> = (0..64)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 64,
                assertions: true,
            },
            3,
        );
        World::new(Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                native_assert: record_check,
                ..crate::test_tables::MOVEMENT
            })),
            ..crate::test_tables::SHARED
        })))
    }

    /// `GetNorthernBridgeEnd` and `GetSouthernBridgeEnd` walk from a middle tile along the
    /// bridge's axis, in the north and the south direction, past another bridge's ramp to the
    /// ramp facing back along the walk; `GetOtherBridgeEnd` walks from one ramp to the other.
    /// No native assertion fails on the way.
    #[test]
    fn bridge_ends_follow_the_bridge_axis() {
        let w = map();
        failed_checks();
        assert_eq!(w.get_bridge_axis(xy(2, 2)), Axis::AXIS_X);
        assert_eq!(w.get_bridge_axis(xy(6, 4)), Axis::AXIS_Y);
        assert_eq!(w.get_northern_bridge_end(xy(4, 2)), xy(1, 2));
        assert_eq!(w.get_southern_bridge_end(xy(2, 2)), xy(5, 2));
        assert_eq!(w.get_northern_bridge_end(xy(6, 4)), xy(6, 1));
        assert_eq!(w.get_southern_bridge_end(xy(6, 2)), xy(6, 5));
        assert_eq!(w.get_other_bridge_end(xy(1, 2)), xy(5, 2));
        assert_eq!(w.get_other_bridge_end(xy(6, 5)), xy(6, 1));
        assert_eq!(failed_checks(), 0);
    }
}
