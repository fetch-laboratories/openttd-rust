/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Clearing ground through `ClearTile_Clear` and `Command<CMD_LANDSCAPE_CLEAR>::Do`, with the
//! prices, ground and neighbour of the original `clear_cmd.cpp` and `landscape_cmd.cpp`.
use crate::clear_map::ClearGround;
use crate::command_type::{CommandCost, DoCommandFlag, DoCommandFlags};
use crate::company::testing::set_price;
use crate::economy_type::{ExpensesType, Price};
use crate::landscape_cmd::fixture::Commands;
use crate::strings_type::StringID;
use crate::test_kit::TestStations;
use crate::tile_type::TileIndex;

const TILE: TileIndex = TileIndex::from_base(20 * 64 + 20);
const WATER: TileIndex = TileIndex::from_base(20 * 64 + 21);
const PRICES: [Price; 4] = [
    Price::PR_CLEAR_GRASS,
    Price::PR_CLEAR_ROUGH,
    Price::PR_CLEAR_ROCKS,
    Price::PR_CLEAR_FIELDS,
];
const GROUNDS: [ClearGround; 5] = [
    ClearGround::CLEAR_GRASS,
    ClearGround::CLEAR_ROUGH,
    ClearGround::CLEAR_ROCKS,
    ClearGround::CLEAR_FIELDS,
    ClearGround::CLEAR_DESERT,
];
const MAX: i64 = i64::MAX;
const MIN: i64 = i64::MIN;

/// A price set, then for each of [`GROUNDS`] its cost without and with snow. Fields under
/// snow turn to grass. `Money` saturates at each step, the snow's difference included.
type Costs = ([i64; 4], [i64; 5], [i64; 5]);
const COSTS: [Costs; 5] = [
    ([0; 4], [0; 5], [0; 5]),
    ([5, 2, 11, 17], [5, 2, 11, 17, 2], [8, 5, 14, 8, 5]),
    ([MAX; 4], [MAX; 5], [MAX; 5]),
    (
        [MIN, MIN + 1, MAX, -7],
        [MIN, MIN + 1, MAX, -7, MIN + 1],
        [MIN + 1, MIN + 2, MAX, MIN + 1, MIN + 2],
    ),
    (
        [1, MAX, MIN, MIN + 1],
        [1, MAX, MIN, MIN + 1, MAX],
        [MAX, MAX, -2, MAX, MAX],
    ),
];

/// Each ground at each density, with and without snow, in play and while the world is
/// generated: bare grass is free, and other ground costs its price, snow the difference
/// between rough land and grass on top. Only an execution changes the map: to grass, full
/// while generating, with the neighbouring water free to flood again. The command charges
/// what the tile's own procedure does, as construction.
#[test]
fn clearing_each_ground_costs_its_price_and_leaves_grass() {
    let stations = TestStations::new();
    let c = Commands::new((6, 6), &stations, |_| {});
    let query = DoCommandFlags::from_element(DoCommandFlag::QueryCost);
    let execute = DoCommandFlags::from_element(DoCommandFlag::Execute);
    for (prices, bare, snowy) in COSTS {
        for (price, value) in PRICES.into_iter().zip(prices) {
            set_price(price, value);
        }
        for (index, ground) in GROUNDS.into_iter().enumerate() {
            for case in 0..16_u32 {
                let (density, snow, generating) = (case % 4, case & 4 != 0, case & 8 != 0);
                let free = ground == ClearGround::CLEAR_GRASS && density == 0 && !snow;
                let expected = match (free, snow) {
                    (true, _) => 0,
                    (_, true) => snowy[index],
                    (_, false) => bare[index],
                };
                for flags in [DoCommandFlags::EMPTY, query, execute] {
                    for command in [false, true] {
                        c.map.with_world(|w| {
                            w.make_clear(TILE, ground, density);
                            if snow {
                                w.make_snow(TILE, density);
                            }
                            w.make_sea(WATER, || true);
                            w.set_non_flooding_water_tile(WATER, true);
                        });
                        let fields = |t| {
                            c.map.with_world(|w| {
                                (
                                    w.types.m3(t),
                                    w.types.m5(t),
                                    w.asserted(|m| {
                                        crate::water_map::is_non_flooding_water_tile(m, WATER)
                                    }),
                                )
                            })
                        };
                        let before = fields(TILE);
                        Commands::dirty();
                        let mut result = CommandCost::new();
                        crate::genworld::set_generating(generating);
                        // Nested in another command, which neither checks nor takes money.
                        let nested = crate::command::RecursiveCommandCounter::new();
                        if command {
                            crate::landscape_cmd::clear_command(
                                c.command,
                                &mut result,
                                TILE,
                                flags,
                            );
                        } else {
                            super::clear_tile_clear(&mut result, TILE, flags, c.shared);
                        }
                        drop(nested);
                        crate::genworld::set_generating(false);
                        let case = format!("{prices:?} {ground:?} {case} {flags:?} {command}");
                        assert!(result.succeeded(), "{case}");
                        assert_eq!(result.get_cost(), expected, "{case}");
                        assert_eq!(
                            result.get_expenses_type(),
                            ExpensesType::EXPENSES_CONSTRUCTION,
                            "{case}"
                        );
                        assert_eq!(
                            result.get_error_message(),
                            StringID::INVALID_STRING_ID,
                            "{case}"
                        );
                        if flags == execute {
                            // `m5` holds the ground above the density.
                            let density = if generating { 3 } else { 0 };
                            assert_eq!(fields(TILE), (Some(0), Some(density), false), "{case}");
                            assert_eq!(Commands::dirty(), [TILE], "{case}");
                        } else {
                            assert_eq!(fields(TILE), before, "{case}");
                            assert!(Commands::dirty().is_empty(), "{case}");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(Commands::draws(), 0);
}
