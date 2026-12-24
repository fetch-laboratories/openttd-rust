/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The price of a tunnel by its length.
use super::{CmdBuildTunnel, Ctx};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::testing::set_price;
use crate::economy_type::Price;
use crate::landscape_cmd::fixture::Commands;
use crate::rail_type::{RailType, RailTypes};
use crate::test_kit::{FakeCost, TestStations};
use crate::tile_type::TileIndex;
use crate::transport_type::TransportType;

/// The tile at `x`, `y` of the 128 by 64 test map.
const fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 128 + x)
}

/// `CmdBuildTunnel` adds a part of the price so far for each tile, an eighth up to 24 tiles and
/// half of the last share again from 25, 50 and 100 tiles on, then the two entrances and the
/// track. The amounts are the original's loop (`tunnelbridge_cmd.cpp`) worked out for a price
/// of 1000 a tile and 100 a piece of track, on free land.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's own company")]
fn a_longer_tunnel_costs_a_smaller_share_more_per_tile() {
    extern "C" fn rail_type_info(_: RailType) -> *const crate::rail::RailTypeInfo {
        std::ptr::dangling()
    }
    extern "C" fn cost_multiplier(_: *const crate::rail::RailTypeInfo) -> u16 {
        8
    }
    let stations = TestStations::new();
    let c = Commands::new((7, 6), &stations, |s| {
        s.rail_type_info = rail_type_info;
        s.rail_type_cost_multiplier = cost_multiplier;
    });
    // SAFETY: The fixture's live record, which nothing borrows.
    unsafe { (*c.company(0)).avail_railtypes = RailTypes::from_base(1) };
    for (price, value) in [
        (Price::PR_BUILD_TUNNEL, 1000),
        (Price::PR_BUILD_RAIL, 100),
        (Price::PR_CLEAR_GRASS, 0),
    ] {
        set_price(price, value);
    }
    for (length, price) in [
        (24, 147_557),
        (25, 157_654),
        (26, 168_376),
        (49, 718_241),
        (50, 741_595),
        (51, 765_676),
        (99, 3_445_244),
        (100, 3_500_002),
        (101, 3_555_614),
    ] {
        // A plateau of height 2 over the tiles between the entrances.
        c.map.with_world(|w| {
            for y in 0..32 {
                for x in 0..128 {
                    let high = (1..=2).contains(&y) && (3..=length + 3).contains(&x);
                    crate::tile_map::set_tile_height(w, at(x, y), if high { 2 } else { 1 });
                }
            }
        });
        let (cost, ret) = (FakeCost::new(), FakeCost::new());
        crate::command::openttd_rust_command_enter();
        Ctx::new(c.tunnel_bridge).cmd_build_tunnel(
            cost.cost(),
            ret.cost(),
            DoCommandFlags::from_element(DoCommandFlag::QueryCost),
            CmdBuildTunnel {
                start_tile: at(2, 1),
                transport_type: TransportType::TRANSPORT_RAIL,
                road_rail_type: RailType::RAILTYPE_RAIL.to_underlying(),
            },
        );
        crate::command::openttd_rust_command_leave();
        let state = cost.state();
        assert!(state.succeeded(), "{length}: {:?}", state.error);
        assert_eq!(state.cost, price, "{length}");
    }
}
