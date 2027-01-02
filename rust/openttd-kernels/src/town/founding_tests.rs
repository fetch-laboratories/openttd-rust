/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Founding, naming and generating towns, and growth along a second road type, over the tables
//! of [`super::command_tests`].
#![deny(unsafe_code)]

use super::command_tests::{CENTRE, CLEAR_FAILS, COMPANY, Fixture, TOWN, cmd_error};
use super::founding::{
    CmdFoundTown, FoundTownContext, FoundingServices, TownSize, cmd_found_town,
    default_towns_for_map_size_with, generate_towns,
};
use super::names::generate_town_name;
use super::*;
use crate::map_func::fixture::TestMap;
use crate::random_func::Randomizer;
use crate::random_func::testing::GAME;
use crate::road::RoadTypeFlags;
use crate::road_type::RoadTypes;
use crate::services::ByteSpan;
use crate::settings_type::settings_newgame;
use crate::table::strings::{STR_ERROR_NO_SPACE_FOR_TOWN, STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB};
use crate::test_kit::{FakeCost, RecordedCost, TestStations, leak};
use crate::townname_type::{TownNameParams, TownNames};
use std::cell::{Cell, RefCell};
use std::ptr;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static TOTALS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// The progress calls that go on before one cancels the generation.
    static PROGRESS: Cell<u32> = const { Cell::new(0) };
    static ROADS: RefCell<Vec<(TileIndex, RoadBits, RoadType)>> =
        const { RefCell::new(Vec::new()) };
}
fn go_on() -> bool {
    let left = PROGRESS.get();
    PROGRESS.set(left.saturating_sub(1));
    left != 0
}
extern "C" fn observe_town_progress(is_set: u8, stage: u8, total: u32) -> u8 {
    assert_eq!(
        crate::genworld::GenWorldProgress::from_underlying(stage),
        crate::genworld::GenWorldProgress::GWP_TOWN
    );
    if is_set != 0 {
        TOTALS.with_borrow_mut(|t| t.push(total));
    }
    u8::from(!go_on())
}
/// The founding table over the fixture's, with `_price[PR_BUILD_TOWN]` at 100.
fn founding(fixture: &Fixture) -> &'static FoundingServices {
    settings_newgame()
        .game_creation
        .custom_town_number
        .set(u16::MAX);
    crate::company::testing::set_price(crate::economy_type::Price::PR_BUILD_TOWN, 100);
    leak(FoundingServices {
        ..*fixture.founding
    })
}
/// The road context of a command that builds no road.
fn road() -> &'static crate::road_cmd::CommandContext {
    leak(crate::road_cmd::CommandContext {
        services: super::commands::fixture::road_commands(),
        cost: ptr::null_mut(),
        ret: ptr::null_mut(),
    })
}
/// `CmdFoundTown` with a custom name, executed.
#[expect(
    unsafe_code,
    reason = "runs the command over the fixture's live tables"
)]
fn found(
    s: &FoundingServices,
    place: (TileIndex, TownSize, TownLayout, bool),
) -> (RecordedCost, i64) {
    let (tile, size, layout, random_location) = place;
    let out = FakeCost::new();
    // SAFETY: The fixture's live tables, the call's own result and the literal name.
    let (extra_money, _) = unsafe {
        cmd_found_town(
            FoundTownContext { s, road: road() },
            out.as_ptr(),
            DoCommandFlags::from_element(DoCommandFlag::Execute),
            CmdFoundTown {
                tile,
                size,
                city: false,
                layout,
                random_location,
                townnameparts: 0,
                text: ByteSpan::of(b"New town"),
            },
        )
    };
    (out.state(), extra_money)
}

/// `CmdFoundTown` refuses a size and a layout past the last and a tile at the map's edge;
/// without the money it succeeds at no cost, returns the whole price as the missing amount
/// and founds nothing. A town that grows no house at a random place is deleted again at each
/// of its 20 attempts, one draw each, and leaves the company as it was.
#[test]
fn a_town_that_cannot_be_founded_leaves_nothing() {
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let s = founding(&fixture);
    fixture.set_money(COMPANY, i64::MAX);
    let (small, original) = (TownSize::TSZ_SMALL, TownLayout::TL_ORIGINAL);
    // 25 tiles from the town of the fixture.
    let free = TileIndex::from_base(CENTRE.base() - 12 * 64 - 13);
    for (size, layout) in [
        (TownSize::TSZ_END, original),
        (TownSize::from_underlying(255), original),
        (small, TownLayout::NUM_TLS),
        (small, TownLayout::from_underlying(255)),
    ] {
        assert_eq!(found(s, (free, size, layout, false)), (cmd_error(), 0));
    }
    // 11 tiles from the edge is too close.
    let edge = TileIndex::from_base(CENTRE.base() - 21 * 64 - 13);
    for tile in [TileIndex::from_base(0), edge] {
        assert_eq!(
            found(s, (tile, small, original, false)),
            (
                RecordedCost {
                    error: STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB,
                    ..cmd_error()
                },
                0
            )
        );
    }
    fixture.set_money(COMPANY, 1499);
    assert_eq!(
        found(s, (free, small, original, false)),
        (
            RecordedCost {
                expense: crate::economy_type::ExpensesType::EXPENSES_OTHER,
                ..RecordedCost::default()
            },
            1500
        )
    );
    assert_eq!(TOWN_POOL.num_items(), 1);
    assert_eq!(GAME.taken(), 0);

    fixture.set_money(COMPANY, i64::MAX);
    crate::session::set_game_mode(crate::openttd::GameMode::GM_EDITOR);
    CLEAR_FAILS.set(true);
    // The first two attempts are at a free tile.
    GAME.set(free.base(), free.base());
    assert_eq!(
        found(s, (CENTRE, small, original, true)),
        (
            RecordedCost {
                error: STR_ERROR_NO_SPACE_FOR_TOWN,
                ..cmd_error()
            },
            0
        )
    );
    assert_eq!((TOWN_POOL.num_items(), GAME.taken()), (1, 20));
    assert_eq!(current_company().base(), COMPANY.base());
    assert!(!generating_exchange(false) && !crate::genworld::generating());
}

/// `GenerateTownName` tries 1000 names: the last of them if it alone is new, and none, with
/// the result untouched and 1000 draws taken, if every one is in use.
#[test]
#[expect(
    unsafe_code,
    reason = "generates into the test's own scratch and result"
)]
fn a_thousand_taken_names_exhaust_the_retries() {
    let stations = TestStations::new();
    let _fixture = Fixture::new(&stations);
    let parameters = TownNameParams::new(0);
    let start = Randomizer {
        state: [0x1234, 0x5678],
    };
    let mut after = Randomizer { state: start.state };
    let draws: Vec<u32> = (0..1000).map(|_| after.next()).collect();
    let taken = |parts: &[u32]| -> TownNames {
        let kind = u32::from(parameters.r#type);
        let lang = kind - crate::strings_type::SPECSTR_TOWNNAME_START.base();
        parts
            .iter()
            .map(|&p| {
                let mut name = Vec::new();
                crate::townname::generate_town_name_string(&mut name, lang as usize, p);
                name
            })
            .collect()
    };
    for (used, found, result) in [(999, true, draws[999]), (1000, false, 0x8765_4321)] {
        let mut names = taken(&draws[..used]);
        let mut random = Randomizer { state: start.state };
        let mut parts = 0x8765_4321;
        // SAFETY: The test's own randomizer, result and scratch, live for the call.
        let named = unsafe {
            generate_town_name(
                &raw mut random,
                &raw mut parts,
                &raw const parameters,
                &raw mut names,
            )
        };
        assert_eq!((named, parts), (found, result));
        assert_eq!(random.state, after.state);
        // Some of the names are the same.
        assert_eq!(names.len(), taken(&draws).len());
    }
}

/// `GetDefaultTownsForMapSize`: 5, 11, 23 and 46 for a map of 256 by 256 tiles, a sixteenth
/// of it rounded up on 64 by 64, and the number of the new game settings for a custom one.
#[test]
#[expect(
    unsafe_code,
    reason = "calls the native entry over the fixture's tables"
)]
fn the_default_number_of_towns_scales_with_the_map() {
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let s = founding(&fixture);
    let numbers = || {
        [0, 1, 2, 3, 4].map(|density| {
            settings_game().difficulty.number_towns.set(density);
            // SAFETY: The fixture's live tables.
            unsafe { default_towns_for_map_size_with(s) }
        })
    };
    assert_eq!(numbers(), [1, 1, 2, 3, 65535]);
    let _map = TestMap::new(8, 8);
    assert_eq!(numbers(), [5, 11, 23, 46, 65535]);
}

/// `GenerateTowns` cancelled at its first, second and third progress call. The total is
/// clamped to 1 and 64000 before the first; the city offset is drawn after it; an attempt at
/// a town, here a draw for its name and 20 of a tile at the map's edge, comes between the next two.
#[test]
#[expect(unsafe_code, reason = "generates over the fixture's live tables")]
fn a_cancelled_town_generation_leaves_the_draws_it_took() {
    crate::language::testing::install_strings(&[]);
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    crate::genworld::set_progress_observer(Some(observe_town_progress));
    for (number, total) in [(0, 1), (2, 2), (u32::MAX, 64000)] {
        for (calls, draws) in [(0, 0), (1, 1), (2, 22)] {
            if calls == 2 && total == 1 {
                continue; // The one attempt has no third progress call.
            }
            let s = founding(&fixture);
            PROGRESS.set(calls);
            // World generation founds the towns, which `CreateRandomTown` asserts.
            crate::genworld::set_generating(true);
            // The seed's third to 22nd draws are tiles at the map's edge.
            GAME.seed(4892);
            // SAFETY: The fixture's live tables.
            let complete = unsafe {
                generate_towns(
                    FoundTownContext {
                        s,
                        road: ptr::null(),
                    },
                    TownLayout::TL_ORIGINAL,
                    Some(number),
                )
            };
            assert_eq!(complete, Err(crate::genworld::Failure::Abort));
            assert_eq!(TOTALS.take(), [total]);
            assert_eq!(GAME.taken(), draws);
            assert_eq!(
                (TOWN_POOL.num_items(), current_company().base()),
                (1, COMPANY.base())
            );
        }
    }
}

fn build_road(
    _: *const crate::road_cmd::CommandContext,
    flags: DoCommandFlags,
    tile: TileIndex,
    bits: RoadBits,
    rt: RoadType,
    town: TownID,
) -> bool {
    assert!(flags.test(DoCommandFlag::Execute) && town == TOWN);
    ROADS.with_borrow_mut(|r| r.push((tile, bits, rt)));
    true
}

/// `TownCanGrowRoad`: a town extends a road of a slower type that towns may build, with the
/// faster type it selects itself, and leaves a type it may not build alone.
#[test]
fn a_town_extends_the_other_road_types_it_may_build() {
    let types = [0, 1].map(|rt| crate::type_registry::roadtypes(RoadType::from_underlying(rt)));
    crate::type_registry::reset_types();
    crate::type_registry::exchange_roadtypes_road(RoadTypes::from_base(0b11));
    types[0].set_max_speed(50);
    let stations = TestStations::new();
    let mut fixture = Fixture::new(&stations);
    let shared = fixture.shared;
    let leaves = &crate::test_tables::TOWN_LEAVES;
    // A straight road along X of type 1, reached from its south-east side.
    fixture.map.set_tile_type(CENTRE, TileType::MP_ROAD);
    fixture.map.set_m4(CENTRE, 1);
    let road_x = RoadBits::ROAD_X;
    fixture.map.set_m5(CENTRE, road_x.to_underlying());
    let town = TOWN_POOL.get(TOWN);
    for (town_build, speed, selected) in [(true, 1, Some(0)), (false, 1, None), (true, 90, Some(1))]
    {
        types[1].set_flags(if town_build {
            RoadTypeFlags::from_element(RoadTypeFlag::TownBuild)
        } else {
            RoadTypeFlags::EMPTY
        });
        types[1].set_max_speed(speed);
        let mut engine = engine(leaves, shared);
        engine.build_road = build_road;
        let mut tile = CENTRE;
        let result = engine.bind(town).grow_town_in_tile(
            TOWN,
            &mut tile,
            road_x,
            DiagDirection::DIAGDIR_NW,
            TownExpandModes::from_element(TownExpandMode::Roads),
        );
        let built = selected.map(|rt| (CENTRE, RoadBits::ROAD_SE, RoadType::from_underlying(rt)));
        assert_eq!(ROADS.take(), Vec::from_iter(built));
        let expected = if selected.is_some() {
            TownGrowthResult::Succeed
        } else {
            TownGrowthResult::Continue
        };
        assert!(result == expected && tile == CENTRE);
    }
}

/// `GenerateTowns` with `larger_towns == 0` skips the `city_random_offset` RNG draw and creates
/// zero cities, while `larger_towns > 0` takes one draw for `city_random_offset` before the
/// first town; `GetDefaultTownsForMapSize` returns `custom_town_number` on custom difficulty.
#[test]
#[expect(
    unsafe_code,
    reason = "runs generate_towns over the fixture's live tables"
)]
fn generate_towns_skips_city_offset_draw_and_creates_no_cities_when_larger_towns_zero() {
    crate::language::testing::install_strings(&[]);
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let s = founding(&fixture);
    let saved_larger = settings_game().economy.larger_towns.get();
    let saved_diff = settings_game().difficulty.number_towns.get();
    let saved_custom = settings_newgame().game_creation.custom_town_number.get();

    // Custom difficulty returns `custom_town_number` directly; standard scales by map size.
    settings_game()
        .difficulty
        .number_towns
        .set(u8::try_from(super::CUSTOM_TOWN_NUMBER_DIFFICULTY).unwrap());
    settings_newgame().game_creation.custom_town_number.set(37);
    // SAFETY: Live fixture table.
    assert_eq!(unsafe { default_towns_for_map_size_with(s) }, 37);
    settings_game().difficulty.number_towns.set(0);
    // SAFETY: Live fixture table.
    assert_ne!(unsafe { default_towns_for_map_size_with(s) }, 37);

    // Abort at the first `increase_generating_world_progress` call (PROGRESS = 1):
    // `larger_towns == 0` consumes 0 draws; `larger_towns == 4` consumes 1 draw (city_random_offset).
    crate::genworld::set_progress_observer(Some(observe_town_progress));
    for (larger, expected_draws) in [(0_u8, 0_u32), (4, 1)] {
        settings_game().economy.larger_towns.set(larger);
        PROGRESS.set(1);
        TOTALS.take();
        crate::genworld::set_generating(true);
        GAME.seed(4892);
        // SAFETY: Live fixture table.
        let res = unsafe {
            generate_towns(
                FoundTownContext {
                    s,
                    road: ptr::null(),
                },
                TownLayout::TL_ORIGINAL,
                Some(3),
            )
        };
        assert_eq!(res, Err(crate::genworld::Failure::Abort));
        assert_eq!(GAME.taken(), expected_draws, "larger_towns={larger}");
    }

    // Running to completion with `larger_towns == 0` creates zero `larger_town` cities.
    crate::type_registry::reset_types();
    let res_svc = super::resolver::ResolverServices {
        shared: fixture.shared,
        towns: fixture.founding.growth,
    };
    let saved_reg = super::resolver::exchange(&raw const res_svc);
    crate::house_definition::reset(&raw const res_svc);
    let road_cost = FakeCost::new();
    let road_ret = FakeCost::new();
    let road_ctx = leak(crate::road_cmd::CommandContext {
        services: leak(crate::road_cmd::RoadCommandServices {
            rail_commands: leak(crate::rail_cmd::RailCommandServices {
                shared: fixture.shared,
                cost: &crate::test_kit::FAKE_COMMAND_COSTS,
                command: fixture.founding.command,
                train: leak(crate::test_tables::TRAIN_LEAVES),
            }),
            ..crate::road_cmd::RoadCommandServices::TEST_TABLE
        }),
        cost: road_cost.as_ptr(),
        ret: road_ret.as_ptr(),
    });
    crate::genworld::set_progress_observer(None);
    settings_game().economy.larger_towns.set(0);
    TOWN_POOL.clean();
    // SAFETY: Serialized test init of building counts after clearing town pool.
    unsafe {
        super::resolver::initialize_building_counts(
            ptr::null_mut(),
            usize::from(crate::house::NEW_HOUSE_OFFSET),
        );
    }
    crate::genworld::set_generating(true);
    GAME.seed(4892);
    // SAFETY: Live fixture table and road context.
    let ok = unsafe {
        generate_towns(
            FoundTownContext { s, road: road_ctx },
            TownLayout::TL_ORIGINAL,
            Some(3),
        )
    };
    assert_eq!(ok, Ok(true));
    assert!(TOWN_POOL.num_items() >= 1);
    for t in TOWN_POOL.iter() {
        // SAFETY: Live town allocated by generate_towns.
        assert!(!unsafe { (*t).larger_town });
    }

    crate::house_definition::reset(saved_reg);
    super::resolver::exchange(saved_reg);
    settings_game().economy.larger_towns.set(saved_larger);
    settings_game().difficulty.number_towns.set(saved_diff);
    settings_newgame()
        .game_creation
        .custom_town_number
        .set(saved_custom);
}
