/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `Command<CMD_BUILD_ROAD>::Do` as another command nests it: the tiles it refuses before the
//! command runs, and the money it asks for.
use super::{CmdBuildRoad, Ctx};
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company::testing::set_price;
use crate::economy_type::Price;
use crate::landscape_cmd::fixture::Commands;
use crate::road::RoadTypeInfo;
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadType, RoadTypes};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY, STR_ERROR_OFF_EDGE_OF_MAP,
};
use crate::test_kit::{FakeCost, TestStations};
use crate::tile_type::{TileIndex, TileType};
use crate::town_type::TownID;

/// The tile at `x`, `y` of the 64 by 64 test map.
const fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}

/// A tile past the map and a void tile fail without a message before the command runs;
/// `AllTiles` lets the void tile through to the command, which reports the map's edge. A company
/// without money cannot build, as a test or an execution, but may ask for the price, and a
/// bankrupt company's command is not charged.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's own company")]
fn a_nested_road_checks_the_tile_and_the_money() {
    extern "C" fn road_info(_: RoadType) -> *const RoadTypeInfo {
        std::ptr::dangling()
    }
    extern "C" fn cost_multiplier(_: *const RoadTypeInfo) -> u16 {
        8
    }
    let stations = TestStations::new();
    let c = Commands::new((6, 6), &stations, |_| {});
    c.set_types(&crate::type_availability::Services {
        road_info,
        road_cost_multiplier: cost_multiplier,
        ..crate::test_tables::TYPE_AVAILABILITY
    });
    // SAFETY: The fixture's live record, which nothing borrows.
    unsafe { (*c.company(0)).avail_roadtypes = RoadTypes::from_base(1) };
    set_price(Price::PR_BUILD_ROAD, 100);
    c.map
        .with_world(|w| w.set_tile_type(at(63, 2), TileType::MP_VOID));

    let build = |tile, flags| -> (Result<i64, StringID>, i64) {
        let (cost, ret) = (FakeCost::new(), FakeCost::new());
        let x = Ctx::new(Commands::road());
        x.build_road_into(
            cost.cost(),
            ret.cost(),
            flags,
            CmdBuildRoad {
                tile,
                pieces: RoadBits::ROAD_X,
                rt: RoadType::ROADTYPE_ROAD,
                toggle_drd: DisallowedRoadDirections::DRD_NONE,
                town_id: TownID::Invalid,
            },
        );
        let state = cost.state();
        // SAFETY: As above.
        let money = unsafe { (*c.company(0)).finances.money };
        let result = if state.succeeded() {
            Ok(state.cost)
        } else {
            Err(state.error)
        };
        (result, money)
    };
    let none = DoCommandFlags::EMPTY;
    let flag = DoCommandFlags::from_element;
    let execute = flag(DoCommandFlag::Execute);
    let refused = (Err(StringID::INVALID_STRING_ID), 0);
    let edge = (Err(STR_ERROR_OFF_EDGE_OF_MAP), 0);
    let poor = (Err(STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY), 0);
    assert_eq!(build(TileIndex::from_base(64 * 64), none), refused);
    assert_eq!(build(at(63, 2), none), refused);
    assert_eq!(build(at(63, 2), flag(DoCommandFlag::AllTiles)), edge);

    // Two road bits at 100 each, on bare grass.
    let tile = at(20, 20);
    assert_eq!(build(tile, none), poor);
    assert_eq!(build(tile, execute), poor);
    assert_eq!(build(tile, flag(DoCommandFlag::QueryCost)), (Ok(200), 0));
    assert_eq!(build(tile, flag(DoCommandFlag::Bankrupt)), (Ok(200), 0));
    assert!(
        c.map
            .with_world(|w| w.is_tile_type(tile, TileType::MP_CLEAR))
    );
}
