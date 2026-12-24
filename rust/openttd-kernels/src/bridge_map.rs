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
//! native build asserts. The setters and the ramp makers write their fields in place.
//! The export at the end serves `bridge_map.cpp`; the shared service table it takes is the
//! immutable process-lifetime table the native facade supplies.
use crate::bitmath_func::{clr_bit8, gb, gb_u8, has_bit, sb, sb_u8, set_bit8};
use crate::bridge::get_bridge_foundation;
use crate::bridge_type::BridgeType;
use crate::company_type::Owner;
use crate::direction_func::{axis_to_diag_dir, diag_dir_to_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::{TileTypeAccess, World};
use crate::rail_type::RailType;
use crate::road_type::{RoadTramType, RoadType};
use crate::services::Services;
use crate::services_assert::native_assert;
use crate::tile_type::{TILE_HEIGHT, TileIndex, TileType};
use crate::transport_type::TransportType;

/// `IsBridgeTile` for a tile no proof covers: `IsTileType`, then the asserting `IsBridge`,
/// kept out of line so the proof's caller stays a compare and two loads.
#[cold]
#[inline(never)]
fn is_bridge_tile_asserted(world: &World<'_>, t: TileIndex) -> bool {
    world.is_tile_type(t, TileType::MP_TUNNELBRIDGE) && world.is_bridge(t)
}

/// `IsBridge`'s bit 7 of `m5`, shared by the asserting reader and `IsBridgeTile`'s proof.
#[inline]
fn is_bridge_of(m5: u8) -> bool {
    has_bit(m5, 7)
}

/// `IsBridgeAbove` over a tile whose range the caller's accessor checks.
fn is_bridge_above(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(gb_u8(m.r#type(t)?, 2, 2) != 0)
}

/// `MakeRoadBridgeRamp`'s arguments after the tile.
#[derive(Clone, Copy)]
pub(crate) struct MakeRoadBridgeRamp {
    /// The new owner of the bridge ramp.
    pub(crate) o: Owner,
    /// The new owner of the road on the bridge.
    pub(crate) owner_road: Owner,
    /// The new owner of the tram on the bridge.
    pub(crate) owner_tram: Owner,
    /// The type of bridge this bridge ramp belongs to.
    pub(crate) bridgetype: BridgeType,
    /// The direction this ramp must be facing.
    pub(crate) d: DiagDirection,
    /// The road type of the bridge.
    pub(crate) road_rt: RoadType,
    /// The tram type of the bridge.
    pub(crate) tram_rt: RoadType,
}

impl World<'_> {
    /// `IsBridge`: checks if this is a bridge, instead of a tunnel.
    #[inline]
    pub(crate) fn is_bridge(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        is_bridge_of(Self::byte(self.types.m5(t)))
    }

    /// `IsBridgeTile`: checks if there is a bridge on this tile.
    ///
    /// The proof: for a tile below the allocation's count, `GetTileType`'s range assertion
    /// cannot fail, and once the type byte shows `MP_TUNNELBRIDGE`, `IsBridge`'s
    /// `assert(IsTileType(t, MP_TUNNELBRIDGE))` cannot either, so the type and bit 7 of `m5`
    /// are two field-sized loads from the tile's fields. The window holds no call and no
    /// write. Any other tile takes `IsTileType` and the asserting `IsBridge` out of line, so
    /// the native handler sees every assertion the original makes there, in its order.
    #[inline]
    pub(crate) fn is_bridge_tile(&self, t: TileIndex) -> bool {
        if t < self.types.count()
            && let Some(fields) = self.types.require_range(t)
        {
            return crate::tile_map::get_tile_type_from_fields(&fields)
                == TileType::MP_TUNNELBRIDGE
                && is_bridge_of(fields.m5());
        }
        is_bridge_tile_asserted(self, t)
    }

    /// `IsBridgeAbove`: checks if a bridge is set above the ground of this tile.
    #[inline]
    pub(crate) fn is_bridge_above(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_bridge_above(m, t))
    }

    /// `GetBridgeType`: determines the type of bridge on a tile.
    #[inline]
    pub(crate) fn get_bridge_type(&self, t: TileIndex) -> BridgeType {
        native_assert!(self.assertions() => self.is_bridge_tile(t));
        gb(u32::from(Self::byte(self.types.m6(t))), 2, 4)
    }

    /// `GetBridgeAxis`: get the axis of the bridge that goes over the tile. Not the axis or the
    /// ramp.
    #[inline]
    pub(crate) fn get_bridge_axis(&self, t: TileIndex) -> Axis {
        native_assert!(self.assertions() => self.is_bridge_above(t));
        Axis::from_underlying(gb_u8(Self::byte(self.types.r#type(t)), 2, 2).wrapping_sub(1))
    }

    /// `GetBridgeEnd`: finds the end of a bridge in the specified direction starting at a
    /// middle tile.
    fn get_bridge_end(&self, mut tile: TileIndex, mut dir: DiagDirection) -> TileIndex {
        let delta = self.dimensions.tile_offs_by_diag_dir(dir);
        dir = reverse_diag_dir(dir);
        loop {
            tile += delta;
            if self.is_bridge_tile(tile) && self.get_tunnel_bridge_direction(tile) == dir {
                return tile;
            }
        }
    }

    /// `GetNorthernBridgeEnd`: finds the northern end of a bridge starting at a middle tile.
    pub(crate) fn get_northern_bridge_end(&self, t: TileIndex) -> TileIndex {
        self.get_bridge_end(
            t,
            reverse_diag_dir(axis_to_diag_dir(self.get_bridge_axis(t))),
        )
    }

    /// `GetSouthernBridgeEnd`: finds the southern end of a bridge starting at a middle tile.
    pub(crate) fn get_southern_bridge_end(&self, t: TileIndex) -> TileIndex {
        self.get_bridge_end(t, axis_to_diag_dir(self.get_bridge_axis(t)))
    }

    /// `GetOtherBridgeEnd`: starting at one bridge end finds the other bridge end.
    pub(crate) fn get_other_bridge_end(&self, tile: TileIndex) -> TileIndex {
        native_assert!(self.assertions() => self.is_bridge_tile(tile));
        self.get_bridge_end(tile, self.get_tunnel_bridge_direction(tile))
    }

    /// `GetBridgeHeight`: get the height ('z') of a bridge.
    pub(crate) fn get_bridge_height(&self, t: TileIndex) -> i32 {
        let (tileh, h) = self.tile_slope_z(t);
        let f = get_bridge_foundation(tileh, diag_dir_to_axis(self.get_tunnel_bridge_direction(t)));

        /* one height level extra for the ramp */
        h.wrapping_add(1)
            .wrapping_add((self.shared.apply_foundation)(f, tileh).z)
    }

    /// `ClearSingleBridgeMiddle`: remove the bridge over the given axis.
    #[inline]
    fn clear_single_bridge_middle(&self, t: TileIndex, a: Axis) {
        let mut r#type = Self::byte(self.types.r#type(t));
        clr_bit8(&mut r#type, 2 + a.to_underlying());
        let _ = self.types.set_kind(t, r#type);
    }

    /// `ClearBridgeMiddle`: removes bridges from the given, that is bridges along the X and Y
    /// axis.
    #[inline]
    pub(crate) fn clear_bridge_middle(&self, t: TileIndex) {
        self.clear_single_bridge_middle(t, Axis::AXIS_X);
        self.clear_single_bridge_middle(t, Axis::AXIS_Y);
    }

    /// `SetBridgeMiddle`: set that there is a bridge over the given axis.
    #[inline]
    pub(crate) fn set_bridge_middle(&self, t: TileIndex, a: Axis) {
        let mut r#type = Self::byte(self.types.r#type(t));
        set_bit8(&mut r#type, 2 + a.to_underlying());
        let _ = self.types.set_kind(t, r#type);
    }

    /// `MakeBridgeRamp`: generic part to make a bridge ramp for both roads and rails.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "SB stores the uint bridge type back into the uint8_t m6"
    )]
    fn make_bridge_ramp(
        &self,
        t: TileIndex,
        o: Owner,
        bridgetype: BridgeType,
        d: DiagDirection,
        tt: TransportType,
    ) {
        self.set_tile_type(t, TileType::MP_TUNNELBRIDGE);
        self.set_tile_owner(t, o);
        self.set_docking_tile(t, false);
        let m = &self.types;
        let _ = (
            m.set_m2(t, 0),
            m.set_m3(t, 0),
            m.set_m4(t, 0),
            m.set_m5(t, 1 << 7 | tt.to_underlying() << 2 | d.to_underlying()),
        );
        let mut m6 = u32::from(Self::byte(m.m6(t)));
        sb(&mut m6, 2, 4, bridgetype);
        let _ = m.set_m6(t, m6 as u8);
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 6, 2, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }

    /// `MakeRoadBridgeRamp`: make a bridge ramp for roads.
    pub(crate) fn make_road_bridge_ramp(&self, t: TileIndex, args: MakeRoadBridgeRamp) {
        let MakeRoadBridgeRamp {
            o,
            owner_road,
            owner_tram,
            bridgetype,
            d,
            road_rt,
            tram_rt,
        } = args;
        self.make_bridge_ramp(t, o, bridgetype, d, TransportType::TRANSPORT_ROAD);
        self.set_road_owner(t, RoadTramType::RTT_ROAD, owner_road);
        if owner_tram != Owner::OWNER_TOWN {
            self.set_road_owner(t, RoadTramType::RTT_TRAM, owner_tram);
        }
        self.set_road_types(t, road_rt, tram_rt);
    }

    /// `MakeRailBridgeRamp`: make a bridge ramp for rails.
    pub(crate) fn make_rail_bridge_ramp(
        &self,
        t: TileIndex,
        o: Owner,
        bridgetype: BridgeType,
        d: DiagDirection,
        rt: RailType,
    ) {
        self.make_bridge_ramp(t, o, bridgetype, d, TransportType::TRANSPORT_RAIL);
        self.set_rail_type(t, rt);
    }

    /// `MakeAqueductBridgeRamp`: make a bridge ramp for aqueducts.
    pub(crate) fn make_aqueduct_bridge_ramp(&self, t: TileIndex, o: Owner, d: DiagDirection) {
        self.make_bridge_ramp(t, o, 0, d, TransportType::TRANSPORT_WATER);
    }

    /// `GetBridgePixelHeight`: get the height ('z') of a bridge in pixels.
    #[inline]
    pub(crate) fn get_bridge_pixel_height(&self, tile: TileIndex) -> i32 {
        self.get_bridge_height(tile)
            .wrapping_mul(TILE_HEIGHT.cast_signed())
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
pub unsafe extern "C" fn openttd_rust_bridge_height(s: *const Services, t: u32) -> i32 {
    // SAFETY: `s` is the canonical immutable table from the native facade.
    World::new(unsafe { &*s }).get_bridge_height(TileIndex::from_base(t))
}

#[cfg(test)]
mod tests {
    use crate::direction_type::Axis;
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::tile_type::TileIndex;

    /// The number of failed native assertions since the last call.
    fn failed_checks() -> usize {
        crate::services_assert::take_failure_count()
    }

    /// Tile (x, y) of the 8x8 fixture map.
    const fn xy(x: u32, y: u32) -> TileIndex {
        TileIndex::from_base(y * 8 + x)
    }

    /// An 8x8 map with two bridges, each with another bridge's ramp between a middle tile and
    /// its end, encoded as `MakeBridgeRamp` and `SetBridgeMiddle` write them:
    /// - an X bridge on row 2 from its northern ramp (1, 2), facing `DIAGDIR_SW`, to its
    ///   southern ramp (5, 2), facing `DIAGDIR_NE`, over (2, 2), (3, 2) and (4, 2); (3, 2) is a
    ///   ramp facing `DIAGDIR_NW`;
    /// - a Y bridge on column 6 from (6, 1), facing `DIAGDIR_SE`, to (6, 5), facing
    ///   `DIAGDIR_NW`, over (6, 2) to (6, 4); (6, 3) is a ramp facing `DIAGDIR_NE`.
    fn map() -> World<'static> {
        map_with(|_| {})
    }

    /// The same map over a backing one tile longer than its count of 64, after `edit` has set
    /// the fields of any tile, the padded tile 64 included.
    fn map_with(edit: impl FnOnce(&mut [BaseTileLayout])) -> World<'static> {
        let mut base: Box<[BaseTileLayout]> = (0..65)
            .map(|_| BaseTileLayout {
                r#type: 0x00,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        // `MakeRailBridgeRamp`'s type byte (`MP_TUNNELBRIDGE << 4`, 0x90) and m5
        // (`1 << 7 | TRANSPORT_RAIL << 2 | d`): 0x80 | direction, with NE 0, SE 1, SW 2, NW 3.
        for (t, m5) in [
            (xy(1, 2), 0x82),
            (xy(3, 2), 0x83),
            (xy(5, 2), 0x80),
            (xy(6, 1), 0x81),
            (xy(6, 3), 0x80),
            (xy(6, 5), 0x83),
        ] {
            base[t.base() as usize].r#type = 0x90;
            base[t.base() as usize].m5 = m5;
        }
        // `SetBridgeMiddle` sets bit 2 + axis of the type byte: 0x04 for `AXIS_X`, 0x08 for
        // `AXIS_Y`.
        for x in 2..=4 {
            base[xy(x, 2).base() as usize].r#type |= 0x04;
        }
        for y in 2..=4 {
            base[xy(6, y).base() as usize].r#type |= 0x08;
        }
        edit(&mut base);
        let extended: Box<[ExtendedTileLayout]> = (0..65)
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

    /// `IsBridgeTile` on a tile inside the map reads the type and `m5` under its proof and
    /// makes no assertion call: true on a bridge head, false on a tunnel head
    /// (`MakeRoadTunnel`'s type byte 0x90 and `m5` `TRANSPORT_ROAD << 2 | DIAGDIR_NE`) and on
    /// a clear tile. On the padded tile past the count, a bridge head, it returns true after
    /// the two failed assertions the original makes there: `GetTileType`'s range assertion
    /// under `IsTileType`, then the same one under `IsBridge`'s `assert(IsTileType(..))`.
    #[test]
    fn bridge_tile_reads_under_its_proof_inside_the_map_and_asserts_past_it() {
        if crate::services_assert::isolate_test_record(
            "bridge_map::tests::bridge_tile_reads_under_its_proof_inside_the_map_and_asserts_past_it",
        ) {
            return;
        }
        let tunnel = xy(0, 0);
        let w = map_with(|base| {
            base[tunnel.base() as usize].r#type = 0x90;
            base[tunnel.base() as usize].m5 = 0x04;
            base[64].r#type = 0x90;
            base[64].m5 = 0x80;
        });
        failed_checks();
        assert!(w.is_bridge_tile(xy(1, 2)));
        assert!(!w.is_bridge_tile(tunnel));
        assert!(!w.is_bridge_tile(xy(7, 7)));
        assert_eq!(failed_checks(), 0);
        assert!(w.is_bridge_tile(TileIndex::from_base(64)));
        assert_eq!(failed_checks(), 2);
    }
}
