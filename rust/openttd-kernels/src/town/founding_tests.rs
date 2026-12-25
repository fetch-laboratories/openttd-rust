/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Founding, naming and generating towns, and growth along a second road type, over the tables
//! of [`super::command_tests`]. Every test holds `GLOBAL_LOCK`.
#![deny(unsafe_code)]

use super::command_tests::{
    CENTRE, CLEAR_FAILS, COMPANY, CURRENT, DRAW, DRAWS, EDITOR, Fixture, TOWN, cmd_error, lock,
};
use super::founding::{
    CmdFoundTown, FoundTownContext, FoundingServices, Frame, TownSize, cmd_found_town,
    generate_towns, openttd_rust_town_default_number,
};
use super::names::generate_town_name;
use super::*;
use crate::map_func::fixture::TestMap;
use crate::news_func::testing::formatted;
use crate::random_func::Randomizer;
use crate::road::{RoadTypeFlags, RoadTypeInfo};
use crate::road_type::RoadTypes;
use crate::services::{ByteSpan, CommandCost};
use crate::table::strings::{STR_ERROR_NO_SPACE_FOR_TOWN, STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB};
use crate::test_kit::{FAKE_COMMAND_COSTS, FakeCost, RecordedCost, TestStations, leak};
use crate::test_tables::unreachable2;
use crate::townname_type::{TownNameParams, TownNames};
use std::cell::{Cell, RefCell};
use std::ptr;

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static DEFICIT: Cell<Option<i64>> = const { Cell::new(None) };
    static TOTALS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /// The progress calls that go on before one cancels the generation.
    static PROGRESS: Cell<u32> = const { Cell::new(0) };
    /// `_settings_game.difficulty.number_towns`, read through the settings catalog.
    pub(super) static DENSITY: Cell<u8> = const { Cell::new(0) };
    /// Whether a town may extend road type 1.
    static TOWN_BUILD: Cell<bool> = const { Cell::new(false) };
    /// The speed of road type 1; type 0 has 50.
    static SPEED: Cell<u16> = const { Cell::new(0) };
    static ROADS: RefCell<Vec<(TileIndex, RoadBits, RoadType)>> =
        const { RefCell::new(Vec::new()) };
}
/// `CommandCost(EXPENSES_OTHER, _price[PR_BUILD_TOWN]); MultiplyCost(multiplier)` at 100.
extern "C" fn initialize_cost(cost: *mut CommandCost, multiplier: i32) {
    let other = crate::economy_type::ExpensesType::EXPENSES_OTHER.to_underlying();
    (FAKE_COMMAND_COSTS.expense_money)(cost, other, i64::from(multiplier) * 100);
}
extern "C" fn money_deficit(_: *mut Frame, cost: *const CommandCost) {
    DEFICIT.set(Some((FAKE_COMMAND_COSTS.money)(cost)));
}
fn go_on() -> bool {
    let left = PROGRESS.get();
    PROGRESS.set(left.saturating_sub(1));
    left != 0
}
extern "C" fn set_progress(_: *mut Frame, total: u32) -> bool {
    TOTALS.with_borrow_mut(|t| t.push(total));
    go_on()
}
extern "C" fn increase_progress(_: *mut Frame) -> bool {
    go_on()
}
extern "C" fn custom_number() -> u16 {
    u16::MAX
}

/// The founding table over the fixture's, with `random` as `_random`.
fn founding(fixture: &Fixture, random: *mut Randomizer) -> &'static FoundingServices {
    leak(FoundingServices {
        initialize_cost,
        money_deficit,
        set_progress,
        increase_progress,
        custom_number,
        set_result: unreachable2,
        random,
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
fn found(s: &FoundingServices, place: (TileIndex, TownSize, TownLayout, bool)) -> RecordedCost {
    let (tile, size, layout, random_location) = place;
    let out = FakeCost::new();
    // SAFETY: The fixture's live tables, the call's own result and the literal name.
    unsafe {
        cmd_found_town(
            FoundTownContext {
                s,
                road: road(),
                frame: ptr::null_mut(),
            },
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
        );
    }
    out.state()
}

/// `CmdFoundTown` refuses a size and a layout past the last and a tile at the map's edge;
/// without the money it succeeds at no cost, returns the whole price as the missing amount
/// and founds nothing. A town that grows no house at a random place is deleted again at each
/// of its 20 attempts, one draw each, and leaves the company as it was.
#[test]
fn a_town_that_cannot_be_founded_leaves_nothing() {
    let _guard = lock();
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let mut random = Randomizer { state: [1, 2] };
    let s = founding(&fixture, &raw mut random);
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
        assert_eq!(found(s, (free, size, layout, false)), cmd_error());
    }
    // 11 tiles from the edge is too close.
    let edge = TileIndex::from_base(CENTRE.base() - 21 * 64 - 13);
    for tile in [TileIndex::from_base(0), edge] {
        assert_eq!(
            found(s, (tile, small, original, false)),
            RecordedCost {
                error: STR_ERROR_TOO_CLOSE_TO_EDGE_OF_MAP_SUB,
                ..cmd_error()
            }
        );
    }
    assert_eq!(DEFICIT.get(), None);
    fixture.set_money(COMPANY, 1499);
    assert_eq!(
        found(s, (free, small, original, false)),
        RecordedCost {
            expense: crate::economy_type::ExpensesType::EXPENSES_OTHER,
            ..RecordedCost::default()
        }
    );
    assert_eq!((DEFICIT.take(), TOWN_POOL.num_items()), (Some(1500), 1));
    assert_eq!(DRAWS.get(), 0);

    fixture.set_money(COMPANY, i64::MAX);
    EDITOR.set(true);
    CLEAR_FAILS.set(true);
    DRAW.set(free.base());
    assert_eq!(
        found(s, (CENTRE, small, original, true)),
        RecordedCost {
            error: STR_ERROR_NO_SPACE_FOR_TOWN,
            ..cmd_error()
        }
    );
    assert_eq!((TOWN_POOL.num_items(), DRAWS.get()), (1, 20));
    assert_eq!(CURRENT.get(), COMPANY.base());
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
    let _guard = lock();
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    // SAFETY: `GLOBAL_LOCK` serializes the town-name list; a built-in generator reads none.
    let parameters = unsafe { TownNameParams::new(0) };
    let start = Randomizer {
        state: [0x1234, 0x5678],
    };
    let mut after = Randomizer { state: start.state };
    let draws: Vec<u32> = (0..1000).map(|_| after.next()).collect();
    let taken = |parts: &[u32]| -> TownNames {
        let kind = u32::from(parameters.r#type);
        parts
            .iter()
            .map(|p| formatted(kind, &[u64::from(*p)]))
            .collect()
    };
    for (used, found, result) in [(999, true, draws[999]), (1000, false, 0x8765_4321)] {
        let mut names = taken(&draws[..used]);
        let mut random = Randomizer { state: start.state };
        let mut parts = 0x8765_4321;
        // SAFETY: The test's own randomizer, result and scratch, live for the call.
        let named = unsafe {
            generate_town_name(
                fixture.shared,
                &raw mut random,
                &raw mut parts,
                &raw const parameters,
                &raw mut names,
            )
        };
        assert_eq!((named, parts), (found, result));
        assert_eq!(random.state, after.state);
        assert_eq!(names.len(), 1000);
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
    let _guard = lock();
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let s = founding(&fixture, ptr::null_mut());
    let numbers = || {
        [0, 1, 2, 3, 4].map(|density| {
            DENSITY.set(density);
            // SAFETY: The fixture's live tables.
            unsafe { openttd_rust_town_default_number(s) }
        })
    };
    assert_eq!(numbers(), [1, 1, 2, 3, 65535]);
    let _map = TestMap::new(8, 8);
    assert_eq!(numbers(), [5, 11, 23, 46, 65535]);
}

/// `GenerateTowns` cancelled at its first, second and third progress call. The total is
/// clamped to 1 and 64000 before the first; the city offset is drawn after it; an attempt at
/// a town, here 20 draws of a tile at the map's edge, comes between the next two.
#[test]
#[expect(unsafe_code, reason = "generates over the fixture's live tables")]
fn a_cancelled_town_generation_leaves_the_draws_it_took() {
    let _guard = lock();
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    DRAW.set(0);
    for (number, total) in [(0, 1), (2, 2), (u32::MAX, 64000)] {
        for (calls, draws, names) in [(0, 0, 0), (1, 1, 0), (2, 21, 1)] {
            if calls == 2 && total == 1 {
                continue; // The one attempt has no third progress call.
            }
            let mut random = Randomizer { state: [3, 4] };
            let s = founding(&fixture, &raw mut random);
            PROGRESS.set(calls);
            DRAWS.set(0);
            let mut result = true;
            // SAFETY: The fixture's live tables and the test's own randomizer.
            let complete = unsafe {
                generate_towns(
                    FoundTownContext {
                        s,
                        road: ptr::null(),
                        frame: ptr::null_mut(),
                    },
                    TownLayout::TL_ORIGINAL,
                    Some(number),
                    &mut result,
                )
            };
            assert!(!complete);
            assert_eq!(TOTALS.take(), [total]);
            assert_eq!(DRAWS.get(), draws);
            let mut after = Randomizer { state: [3, 4] };
            for _ in 0..names {
                after.next();
            }
            assert_eq!(random.state, after.state);
            assert_eq!((TOWN_POOL.num_items(), CURRENT.get()), (1, COMPANY.base()));
        }
    }
}

extern "C" fn road_choice(rt: u8) -> RoadChoice {
    RoadChoice {
        introduction_date: crate::timer_game_calendar::CalendarDate::from_base(0),
        max_speed: if rt == 0 { 50 } else { SPEED.get() },
        town_build: rt == 0 || TOWN_BUILD.get(),
    }
}
/// The road type itself, as its info's address.
extern "C" fn road_type_info(rt: RoadType) -> *const RoadTypeInfo {
    ptr::without_provenance(usize::from(rt.to_underlying()) + 1)
}
extern "C" fn road_type_flags(info: *const RoadTypeInfo) -> RoadTypeFlags {
    if info.addr() == 1 || TOWN_BUILD.get() {
        RoadTypeFlags::from_element(RoadTypeFlag::TownBuild)
    } else {
        RoadTypeFlags::from_base(0)
    }
}
extern "C" fn road_types() -> *const crate::type_availability::Services {
    leak(crate::type_availability::Services {
        road_info: road_type_info,
        road_flags: road_type_flags,
        ..crate::test_tables::TYPE_AVAILABILITY
    })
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
    let _guard = lock();
    let both = RoadTypes::from_base(0b11);
    let saved = crate::type_registry::exchange_roadtypes_road(both);
    let stations = TestStations::new();
    let mut fixture = Fixture::new(&stations);
    let mut shared = *fixture.shared;
    shared.type_availability = road_types;
    let shared = leak(shared);
    let leaves = leak(Leaves {
        shared,
        road_info: road_choice,
        ..crate::test_tables::TOWN_LEAVES
    });
    // A straight road along X of type 1, reached from its south-east side.
    fixture.map.set_tile_type(CENTRE, TileType::MP_ROAD);
    fixture.map.set_m4(CENTRE, 1);
    let road_x = RoadBits::ROAD_X;
    fixture.map.set_m5(CENTRE, road_x.to_underlying());
    let town = TOWN_POOL.get(TOWN);
    for (town_build, speed, selected) in [(true, 1, Some(0)), (false, 1, None), (true, 90, Some(1))]
    {
        TOWN_BUILD.set(town_build);
        SPEED.set(speed);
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
    crate::type_registry::exchange_roadtypes_road(saved);
}
