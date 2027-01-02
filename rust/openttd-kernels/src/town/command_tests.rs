/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The town commands of `town_cmd.cpp` over the production pools: the deity's commands, the
//! actions a company can afford, the search for a statue's site, bribes, and the nearest town.
#![deny(unsafe_code)]

use super::commands::{
    CmdDoTownAction, CmdExpandTown, CmdTownCargoGoal, CmdTownGrowthRate, CmdTownRating,
    CmdTownSetText, CommandServices, cmd_do_town_action, cmd_expand_town, cmd_town_cargo_goal,
    cmd_town_growth_rate, cmd_town_rating, cmd_town_set_text, fixture::deletion_commands,
    get_mask_of_town_actions,
};
use super::founding::FoundingServices;
use super::record::fixture::TestTowns;
use super::*;
use crate::base_station_base as stations;
use crate::cargo_registry::TestCargoRegistry;
use crate::cargotype::CargoSpec;
use crate::command_type::CommandCost;
use crate::economy_type::ExpensesType;
use crate::map_func::fixture::TestMap;
use crate::news_func::testing as news;
use crate::random_func::testing::GAME;
use crate::services::ByteSpan;
use crate::strings_type::StringID;
use crate::table::strings::{STR_ERROR_BRIBE_FAILED, STR_ERROR_STATUE_NO_SUITABLE_PLACE};
use crate::test_kit::{TestCompanies, TestStations, leak};
use crate::test_tables as tables;
use crate::window_func::testing::{self as windows, Effect};
use std::cell::Cell;
use std::ptr;

pub(super) const COMPANY: CompanyID = CompanyID::from_base(0);
const RIVAL: CompanyID = CompanyID::from_base(1);
/// The town of the commands, in the middle of a 64x64 map.
pub(super) const TOWN: TownID = TownID::from_base(3);
pub(super) const CENTRE: TileIndex = TileIndex::from_base(32 * 64 + 32);

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static LOCAL: Cell<bool> = const { Cell::new(true) };
    /// Whether every landscape clearance fails.
    pub(super) static CLEAR_FAILS: Cell<bool> = const { Cell::new(false) };
    static COMMANDS: Cell<*const CommandServices> = const { Cell::new(ptr::null()) };
    static STATIONS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(ptr::null()) };
    static IDENTITY: Cell<*const crate::company_identity::Services> =
        const { Cell::new(ptr::null()) };
    static LANDSCAPE: Cell<*const crate::landscape_cmd::LandscapeServices> =
        const { Cell::new(ptr::null()) };
    static LANDSCAPE_FAIL: Cell<*const crate::landscape_cmd::LandscapeServices> =
        const { Cell::new(ptr::null()) };
    static CATCHMENT: Cell<*const crate::station::CatchmentServices> =
        const { Cell::new(ptr::null()) };
    static TYPE_AVAIL: Cell<*const crate::type_availability::Services> =
        const { Cell::new(ptr::null()) };
    static ROAD_CMD: Cell<*const crate::road_cmd::RoadCommandServices> =
        const { Cell::new(ptr::null()) };
    static CLEAR_CALLS: Cell<usize> = const { Cell::new(0) };
}
/// The observed summary of a `CommandCost` for equality checks in tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ObservedCost {
    pub(super) failed: bool,
    pub(super) cost: i64,
    pub(super) expense: ExpensesType,
    pub(super) error: StringID,
}
impl Default for ObservedCost {
    fn default() -> Self {
        Self {
            failed: false,
            cost: 0,
            expense: ExpensesType::INVALID_EXPENSES,
            error: StringID::INVALID_STRING_ID,
        }
    }
}
impl ObservedCost {
    pub(super) fn of(cost: &CommandCost) -> Self {
        Self {
            failed: cost.failed(),
            cost: cost.get_cost(),
            expense: cost.get_expenses_type(),
            error: cost.get_error_message(),
        }
    }
    pub(super) fn succeeded(self) -> bool {
        !self.failed
    }
}
fn void_map() -> *mut crate::map::MapStorage {
    let base: Box<[crate::map::BaseTileLayout]> = (0..64 * 64)
        .map(|_| crate::map::BaseTileLayout {
            r#type: TileType::MP_VOID.to_underlying() << 4,
            height: 0,
            m2: 0,
            m1: 0,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    let extended: Box<[crate::map::ExtendedTileLayout]> = (0..64 * 64)
        .map(|_| crate::map::ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    Box::into_raw(Box::new(crate::map::MapStorage {
        base: Box::leak(base).as_mut_ptr(),
        extended: Box::leak(extended).as_mut_ptr(),
        log_x: 6,
        log_y: 6,
        size_x: 64,
        size_y: 64,
        size: 64 * 64,
        tile_mask: 64 * 64 - 1,
        initial_land_count: 64 * 64,
        assertions: false,
    }))
}
extern "C" fn local_company() -> u8 {
    if LOCAL.get() {
        current_company().base()
    } else {
        CompanyID::COMPANY_SPECTATOR.base()
    }
}
extern "C" fn company_identity() -> *const crate::company_identity::Services {
    IDENTITY.get()
}
extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
    CLEAR_CALLS.set(CLEAR_CALLS.get() + 1);
    if CLEAR_FAILS.get() {
        LANDSCAPE_FAIL.get()
    } else {
        LANDSCAPE.get()
    }
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATIONS.get()
}
extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT.get()
}
extern "C" fn type_availability() -> *const crate::type_availability::Services {
    TYPE_AVAIL.get()
}
extern "C" fn road_commands() -> *const crate::road_cmd::RoadCommandServices {
    ROAD_CMD.get()
}
extern "C" fn commands() -> *const CommandServices {
    COMMANDS.get()
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    leak(crate::water::fixture())
}

/// The command tables over a flat 64x64 map of clear land, two companies and a station pool.
pub(super) struct Fixture {
    pub(super) commands: &'static CommandServices,
    pub(super) shared: &'static Services,
    pub(super) founding: &'static FoundingServices,
    companies: TestCompanies,
    pub(super) town: *mut Town,
    pub(super) towns: TestTowns,
    pub(super) map: TestMap,
}
impl Fixture {
    /// The tables, with `stations` as the station pool.
    pub(super) fn new(stations: &TestStations) -> Self {
        set_current_company(COMPANY);
        LOCAL.set(true);
        let economy = &settings_game().economy;
        for on in [
            &economy.fund_roads,
            &economy.fund_buildings,
            &economy.exclusive_rights,
            &economy.bribe,
        ] {
            on.set(true);
        }
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        CLEAR_FAILS.set(false);
        let mut companies = TestCompanies::new();
        for id in [COMPANY, RIVAL] {
            companies.add(id, |c| c.finances.clear_limit = u32::MAX);
        }
        let identity = &tables::COMPANY_IDENTITY;
        IDENTITY.set(identity);
        let settings = settings_game();
        settings.difficulty.infinite_money.set(false);
        settings.difficulty.number_towns.set(0);
        settings.economy.town_growth_rate.set(1);
        settings.economy.larger_towns.set(4);
        settings
            .economy
            .found_town
            .set(crate::town_type::TownFounding::TF_CUSTOM_LAYOUT);
        settings.economy.allow_town_level_crossings.set(true);
        settings.construction.build_on_slopes.set(true);
        settings.game_creation.town_name.set(0);
        let map = TestMap::new(6, 6)
            .with_shared(|s| {
                s.company_identity = company_identity;
                s.local_company = local_company;
                s.station_pool = stations.slot();
                s.water_services = water_services;
                s.station_commands = station_commands;
                s.station_catchment = station_catchment;
                s.type_availability = type_availability;
                s.road_commands = road_commands;
            })
            .with_movement();
        crate::viewport::testing::bind();
        let shared: &'static Services = leak(*map.shared());
        let command = leak(crate::services::CommandServices {
            landscape_commands,
            shared,
            ..tables::COMMANDS
        });
        let mut owners = crate::tile_owner::Services::TEST_TABLE;
        owners.shared = shared;
        let growth = leak(Leaves {
            houses: leak(house::HouseServices { commands: command }),
        });
        crate::animated_tile::exchange(leak(crate::animated_tile::Services {
            shared,
            town: growth,
            ..crate::animated_tile::Services::TEST_TABLE
        }));
        CATCHMENT.set(leak(crate::station::CatchmentServices {
            shared,
            town: growth,
            ..crate::station::CatchmentServices::TEST_TABLE
        }));
        let engines = leak(crate::test_kit::TestEngines::new());
        TYPE_AVAIL.set(leak(crate::type_availability::Services {
            shared,
            capabilities: leak(
                crate::engine_capabilities::test_table_with_shared(shared)
                    .with_pool(engines.slot()),
            ),
        }));
        let rail = leak(crate::rail_cmd::RailCommandServices {
            command,
            shared,
            train: leak(tables::TRAIN_LEAVES),
        });
        ROAD_CMD.set(leak(crate::road_cmd::RoadCommandServices {
            rail_commands: rail,
            ..crate::road_cmd::RoadCommandServices::TEST_TABLE
        }));
        STATIONS.set(leak(crate::station_cmd::CommandServicesTable {
            command,
            shared,
            ..tables::STATION_COMMANDS
        }));
        let objects = leak(crate::objects::ObjectServices {
            command,
            company: leak(crate::company::Services {
                identity,
                shared,
                ..tables::COMPANY
            }),
            resolver: ptr::null(),
            shared,
            towns: growth,
        });
        owners.objects = objects;
        let tile_procs = leak(crate::landscape_cmd::TileServices {
            owners: leak(owners),
            ..tables::LANDSCAPE_TILES
        });
        LANDSCAPE.set(leak(crate::landscape_cmd::LandscapeServices {
            commands: command,
            shared,
            tile_procs,
        }));
        let fail_shared = leak(Services {
            map: void_map(),
            ..*shared
        });
        LANDSCAPE_FAIL.set(leak(crate::landscape_cmd::LandscapeServices {
            commands: command,
            shared: fail_shared,
            tile_procs,
        }));
        let _ = deletion_commands(shared);
        let founding: &'static FoundingServices = leak(FoundingServices {
            command,
            commands,
            growth,
            shared,
        });
        let commands = leak(CommandServices {
            founding,
            objects,
            assertions: true,
        });
        COMMANDS.set(commands);
        let towns = TestTowns::new();
        let town = towns.add_at(TOWN.base(), |t| t.xy = CENTRE);
        windows::take();
        news::take();
        Self {
            commands,
            shared,
            founding,
            companies,
            town,
            towns,
            map,
        }
    }
    /// `_company`'s money.
    #[expect(unsafe_code, reason = "a store to the test's own company")]
    pub(super) fn set_money(&self, company: CompanyID, money: i64) {
        // SAFETY: The fixture's live record; one field-sized store.
        unsafe { (*self.companies.record(company)).finances.money = money };
    }
    /// The town's fields, of which no reference outlives `f`.
    #[expect(unsafe_code, reason = "a borrow of the test's own town")]
    fn with_town<R>(&self, f: impl FnOnce(&mut Town) -> R) -> R {
        // SAFETY: The pool's live town; nothing else reaches it while `f` runs.
        f(unsafe { &mut *self.town })
    }
    /// The recorded result of a command run test, then execute; the two results are equal and
    /// the test changes nothing that `state` reads.
    fn run<S: PartialEq + std::fmt::Debug>(
        &self,
        command: impl Fn(DoCommandFlags, &mut CommandCost),
        state: impl Fn(&mut Town) -> S,
    ) -> ObservedCost {
        let before = (self.with_town(&state), GAME.copy().state);
        let mut test = CommandCost::new();
        command(DoCommandFlags::EMPTY, &mut test);
        assert_eq!(
            (self.with_town(&state), GAME.copy().state),
            before,
            "a test run"
        );
        let mut execute = CommandCost::new();
        command(
            DoCommandFlags::from_element(DoCommandFlag::Execute),
            &mut execute,
        );
        assert_eq!(ObservedCost::of(&execute), ObservedCost::of(&test));
        ObservedCost::of(&execute)
    }
    #[expect(unsafe_code, reason = "the fixture's live tables")]
    fn action<S: PartialEq + std::fmt::Debug>(
        &self,
        action: TownAction,
        state: impl Fn(&mut Town) -> S,
    ) -> ObservedCost {
        let cmd = CmdDoTownAction {
            town_id: TOWN,
            action,
        };
        self.run(
            // SAFETY: The fixture's live tables and the call's own result.
            |flags, out| unsafe { cmd_do_town_action(self.commands, out, flags, cmd) },
            state,
        )
    }
    #[expect(unsafe_code, reason = "the fixture's live tables")]
    fn mask(&self, company: CompanyID) -> u8 {
        // SAFETY: The fixture's live tables and town.
        unsafe { get_mask_of_town_actions(self.commands, company, self.town) }.base()
    }
}
/// `CMD_ERROR`.
pub(super) fn cmd_error() -> ObservedCost {
    ObservedCost {
        failed: true,
        ..ObservedCost::default()
    }
}

/// The five commands of a Game Script. `OWNER_DEITY` alone may run them, for a live town, an
/// effect below `TAE_END` that some cargo has, a live company and some way to expand.
/// `CmdTownRating` clamps to `RATING_MINIMUM` and `RATING_MAXIMUM`; `CmdTownGrowthRate` sets
/// `CustomGrowth` for every rate but 0, scales the counter below the old rate and takes the new
/// rate for one at or above it.
#[test]
#[expect(
    unsafe_code,
    reason = "runs the commands over the fixture's live tables"
)]
fn deity_commands_check_and_store_as_the_original() {
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let _cargo = TestCargoRegistry::new().spec(
        2,
        CargoSpec {
            label: crate::cargo_type::CargoLabel::from_base(0x4D41_494C),
            bitnum: 2,
            town_acceptance_effect: TownAcceptanceEffect::TAE_MAIL,
            ..CargoSpec::DEFAULT
        },
    );
    let s = fixture.commands;
    let dead = TownID::from_base(4);
    let state = |t: &mut Town| {
        (
            t.goal,
            t.text.to_vec(),
            (t.growth_rate, t.grow_counter, t.flags),
            t.ratings,
        )
    };
    let goal = |town_id, tae, goal| {
        fixture.run(
            // SAFETY: The fixture's live tables and the call's own result; as below.
            |flags, out| unsafe {
                cmd_town_cargo_goal(s, out, flags, CmdTownCargoGoal { town_id, tae, goal });
            },
            state,
        )
    };
    let text = |town_id, text: &[u8]| {
        let text = ByteSpan::of(text);
        fixture.run(
            // SAFETY: As above; the text lives for the call.
            |flags, out| unsafe {
                cmd_town_set_text(out, flags, CmdTownSetText { town_id, text });
            },
            state,
        )
    };
    let rate = |town_id, growth_rate| {
        let cmd = CmdTownGrowthRate {
            town_id,
            growth_rate,
        };
        // SAFETY: As above.
        fixture.run(
            |flags, out| unsafe { cmd_town_growth_rate(s, out, flags, cmd) },
            state,
        )
    };
    let rating = |town_id, company_id, rating| {
        let cmd = CmdTownRating {
            town_id,
            company_id,
            rating,
        };
        // SAFETY: As above.
        fixture.run(
            |flags, out| unsafe { cmd_town_rating(s, out, flags, cmd) },
            state,
        )
    };
    let expand = |town_id, modes| {
        let cmd = CmdExpandTown {
            town_id,
            grow_amount: 1,
            modes,
        };
        let mut out = CommandCost::new();
        // SAFETY: As above; a test run reads no road context.
        unsafe { cmd_expand_town(s, ptr::null(), &mut out, DoCommandFlags::EMPTY, cmd) };
        ObservedCost::of(&out)
    };
    let (mail, food) = (
        TownAcceptanceEffect::TAE_MAIL,
        TownAcceptanceEffect::TAE_FOOD,
    );
    let buildings = TownExpandModes::from_element(TownExpandMode::Buildings);

    // A company may run none of them.
    let before = fixture.with_town(state);
    for refused in [
        goal(TOWN, mail, 1),
        text(TOWN, b"A"),
        rate(TOWN, 1),
        rating(TOWN, COMPANY, 1),
        expand(TOWN, buildings),
    ] {
        assert_eq!(refused, cmd_error());
    }
    set_current_company(CompanyID::OWNER_DEITY);
    for refused in [
        goal(dead, mail, 1),
        goal(TOWN, food, 1),
        goal(TOWN, TownAcceptanceEffect::TAE_END, 1),
        goal(TOWN, TownAcceptanceEffect::from_underlying(255), 1),
        text(dead, b"A"),
        rate(dead, 1),
        rating(dead, COMPANY, 1),
        rating(TOWN, CompanyID::from_base(2), 1),
        rating(TOWN, CompanyID::Invalid, 1),
        expand(dead, buildings),
        expand(TOWN, TownExpandModes::from_base(0)),
    ] {
        assert_eq!(refused, cmd_error());
    }
    assert_eq!(fixture.with_town(state), before);

    let done = ObservedCost::default();
    assert_eq!(expand(TOWN, buildings), done);
    // The scenario editor expands a town for any company.
    set_current_company(COMPANY);
    crate::session::set_game_mode(GameMode::GM_EDITOR);
    assert_eq!(expand(TOWN, buildings), done);
    crate::session::set_game_mode(GameMode::GM_NORMAL);
    set_current_company(CompanyID::OWNER_DEITY);

    assert_eq!(goal(TOWN, mail, u32::MAX), done);
    assert_eq!(
        fixture.with_town(|t| t.goal[usize::from(mail.to_underlying())]),
        u32::MAX
    );
    for bytes in [&b"A\0B"[..], b"", b"text"] {
        assert_eq!(text(TOWN, bytes), done);
        assert_eq!(fixture.with_town(|t| t.text.to_vec()), bytes);
    }
    windows::take();
    for (given, stored) in [(-32768, -1000), (32767, 1000), (500, 500), (-1000, -1000)] {
        assert_eq!(rating(TOWN, RIVAL, given), done);
        assert_eq!(
            fixture.with_town(|t| (t.ratings[0], t.ratings[1])),
            (0, stored)
        );
        assert_eq!(
            windows::take(),
            [Effect::InvalidateWindowData(
                WindowClass::WC_TOWN_AUTHORITY,
                WindowNumber::from(TOWN),
                0,
                false
            )]
        );
    }

    let growth = |t: &mut Town| {
        (
            t.growth_rate,
            t.grow_counter,
            t.flags.test(TownFlag::CustomGrowth),
        )
    };
    // The counter at, above and below the old rate.
    for (old, given, new) in [
        ((10, 10), 1, (1, 1, true)),
        ((10, 11), 65535, (65535, 65535, true)),
        ((10, 9), 100, (100, 90, true)),
        ((0, 0), 7, (7, 7, true)),
    ] {
        fixture.with_town(|t| (t.growth_rate, t.grow_counter) = old);
        assert_eq!(rate(TOWN, given), done);
        assert_eq!(fixture.with_town(growth), new);
    }
    assert_eq!(rate(TOWN, 0), done);
    assert!(!fixture.with_town(growth).2);
}

/// `GetMaskOfTownActions` and `CmdDoTownAction` at a price of 1000: each action from its own
/// price on, for the queried company's money; no action for a spectator or an unwanted company;
/// each setting off; a bribe at `RATING_BRIBE_MAXIMUM`, which compares the rights with
/// `_current_company`, not with the queried company. Funding buildings one below its price is
/// refused and changes nothing.
#[test]
fn affordable_actions_follow_the_original() {
    // The original's `_town_action_costs` times 1000, shifted right by 8.
    const PRICES: [i64; 8] = [7, 15, 35, 136, 187, 207, 457, 683];
    let earlier = crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, 1000);
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    fixture.with_town(|t| t.ratings = [0; 15]);
    for (company, peer) in [(COMPANY, RIVAL), (RIVAL, COMPANY)] {
        fixture.set_money(peer, i64::MAX);
        let mut balances = vec![-1, 0];
        balances.extend(PRICES.iter().flat_map(|p| [p - 1, *p, p + 1]));
        for money in balances {
            fixture.set_money(company, money);
            let affordable = PRICES.iter().filter(|p| money >= **p).count();
            // The prices rise, so the affordable actions are the first ones.
            let expected = u8::try_from((1_u32 << affordable) - 1).unwrap();
            assert_eq!(fixture.mask(company), expected, "{money}");
            assert_eq!(fixture.mask(peer), 0xFF);
        }
        fixture.set_money(company, i64::MAX);
    }

    assert_eq!(fixture.mask(CompanyID::COMPANY_SPECTATOR), 0);
    let economy = &settings_game().economy;
    for (setting, without) in [
        (&economy.fund_roads, !(1 << 3)),
        (&economy.fund_buildings, !(1 << 5)),
        (&economy.exclusive_rights, !(1 << 6)),
        (&economy.bribe, !(1 << 7)),
    ] {
        setting.set(false);
        assert_eq!(fixture.mask(COMPANY), without);
        setting.set(true);
    }
    fixture.with_town(|t| {
        t.statues.set(COMPANY);
    });
    assert_eq!((fixture.mask(COMPANY), fixture.mask(RIVAL)), (0xEF, 0xFF));
    fixture.with_town(|t| t.unwanted[0] = 1);
    assert_eq!((fixture.mask(COMPANY), fixture.mask(RIVAL)), (0, 0xFF));
    // An unwanted company may act again while bribes are off.
    economy.bribe.set(false);
    assert_eq!(fixture.mask(COMPANY), 0x6F);
    economy.bribe.set(true);

    // The rival's best rating: no bribe without rights, nor while the current company has them.
    fixture.with_town(|t| t.ratings[1] = 800);
    assert_eq!(fixture.mask(RIVAL), 0x7F);
    fixture.with_town(|t| (t.exclusivity, t.exclusive_counter) = (COMPANY, 12));
    assert_eq!(fixture.mask(RIVAL), 0x3F);
    set_current_company(RIVAL);
    assert_eq!(fixture.mask(RIVAL), 0xBF);
    fixture.with_town(|t| t.ratings[1] = 799);
    set_current_company(COMPANY);
    assert_eq!(fixture.mask(RIVAL), 0xBF);
    fixture.with_town(|t| {
        (t.exclusivity, t.exclusive_counter) = (CompanyID::Invalid, 0);
        t.unwanted[0] = 0;
    });

    let funded = |t: &mut Town| (t.fund_buildings_months, t.grow_counter, t.growth_rate);
    assert_eq!(
        fixture.action(TownAction::from_underlying(255), funded),
        cmd_error()
    );
    fixture.set_money(COMPANY, PRICES[5] - 1);
    let before = fixture.with_town(funded);
    assert_eq!(
        fixture.action(TownAction::FundBuildings, funded),
        cmd_error()
    );
    assert_eq!(fixture.with_town(funded), before);
    fixture.set_money(COMPANY, PRICES[5]);
    assert_eq!(
        fixture.action(TownAction::FundBuildings, funded),
        ObservedCost {
            cost: PRICES[5],
            expense: ExpensesType::EXPENSES_OTHER,
            ..ObservedCost::default()
        }
    );
    assert_eq!(fixture.with_town(funded).0, 3);
    assert_eq!(GAME.taken(), 0);
    crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, earlier);
}

/// `TownActionBuildStatue`: no site while a road covers each of the 81 tiles, and the last tile
/// of the spiral once it alone is clear. The statue belongs to the company and the town, and
/// `BuildObject`'s one tile takes the only draw.
#[test]
fn a_statue_takes_the_last_tile_of_the_search() {
    let earlier = crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, 1000);
    crate::newgrf_object::reset_objects();
    let _objects = crate::object_base::fixture::TestObjects::new();
    let stations = TestStations::new();
    let mut fixture = Fixture::new(&stations);
    fixture.set_money(COMPANY, i64::MAX);
    GAME.set(0x5A, 0);
    let mut sites = Vec::new();
    let mut spiral = crate::spiral::square(32, 32, 9, 64, 64);
    while !spiral.is_end() {
        sites.push(TileIndex::from_base(spiral.y * 64 + spiral.x));
        spiral = spiral.advance(64, 64);
    }
    assert_eq!(sites.len(), 81);
    for tile in &sites {
        fixture.map.set_tile_type(*tile, TileType::MP_ROAD);
    }
    let statues = |t: &mut Town| t.statues;
    assert_eq!(
        fixture.action(TownAction::BuildStatue, statues),
        ObservedCost {
            failed: true,
            error: STR_ERROR_STATUE_NO_SUITABLE_PLACE,
            ..ObservedCost::default()
        }
    );
    assert_eq!((GAME.taken(), fixture.with_town(statues).base()), (0, 0));

    let last = sites[80];
    fixture.map.set_tile_type(last, TileType::MP_CLEAR);
    assert_eq!(
        fixture.action(TownAction::BuildStatue, statues),
        ObservedCost {
            cost: 187,
            expense: ExpensesType::EXPENSES_OTHER,
            ..ObservedCost::default()
        }
    );
    assert_eq!((GAME.taken(), fixture.with_town(statues).base()), (1, 1));
    assert_eq!(current_company().base(), COMPANY.base());
    let world = crate::map_func::World::new(fixture.shared);
    assert_eq!(
        (world.kind(last), world.owner(last)),
        (TileType::MP_OBJECT, COMPANY)
    );
    let statue = crate::object_base::ObjectRef::get_by_tile(&world, last);
    assert_eq!(
        (statue.r#type(), statue.town(), statue.location_tile()),
        (
            crate::object_type::ObjectType::OBJECT_STATUE,
            fixture.town,
            last
        )
    );
    assert!(
        sites[..80]
            .iter()
            .all(|t| world.kind(*t) == TileType::MP_ROAD)
    );
    crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, earlier);
}

/// `TownActionBribe`: one draw either way. A success raises the rating by 200 and ends another
/// company's rights; a failure makes the company unwanted for 6 months, clears the ratings of
/// its stations of this town alone, lowers a rating above -50 to it, and shows the error to
/// the local company alone.
#[test]
#[expect(unsafe_code, reason = "loads fields of the test's own stations")]
fn a_bribe_changes_what_the_original_changes() {
    let earlier = crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, 1000);
    let _cheats = crate::cheat::TestCheats::magic_bulldozer(false);
    let mut pool = TestStations::new();
    let near: Vec<_> = (0..4)
        .map(|n| pool.add(crate::station_type::StationID::from_base(n), |_| ()))
        .collect();
    let fixture = Fixture::new(&pool);
    fixture.set_money(COMPANY, i64::MAX);
    let neighbour = fixture.towns.add_at(5, |_| ());
    // This town's two stations and the neighbour's two, each one of each company's.
    for (n, st) in near.iter().enumerate() {
        stations::set_town(*st, if n < 2 { fixture.town } else { neighbour });
        stations::set_owner(*st, if n % 2 == 0 { COMPANY } else { RIVAL });
    }
    let failed = news::error_message(
        news::encoded(STR_ERROR_BRIBE_FAILED.base(), &[]),
        Vec::new(),
        0,
    );
    let dirty = Effect::SetWindowDirty(WindowClass::WC_TOWN_AUTHORITY, WindowNumber::from(TOWN));
    let state = |t: &mut Town| {
        (
            t.ratings[0],
            t.unwanted[0],
            (t.exclusivity, t.exclusive_counter),
        )
    };
    let rights = (RIVAL, 12);
    for (local, initial, draw, expected, repaints) in [
        (true, 500, 0xFFFF, (700, 0, (CompanyID::Invalid, 0)), 2),
        (true, -51, 0, (-51, 6, rights), 1),
        (true, -50, 0, (-50, 6, rights), 1),
        (true, -49, 0, (-50, 6, rights), 2),
        (false, -49, 0, (-50, 6, rights), 2),
    ] {
        fixture.with_town(|t| {
            (t.ratings[0], t.unwanted[0]) = (initial, 0);
            (t.exclusivity, t.exclusive_counter) = rights;
        });
        for (n, st) in (0_u8..).zip(&near) {
            // SAFETY: The test's live stations; no other borrow of them is held.
            for (cargo, ge) in (0_u8..).zip(unsafe { &mut (**st).members.goods }) {
                ge.rating = 70 + 20 * n + cargo;
            }
        }
        LOCAL.set(local);
        GAME.set(draw, 0);
        windows::take();
        news::take();
        assert!(fixture.action(TownAction::Bribe, state).succeeded());
        assert_eq!((fixture.with_town(state), GAME.taken()), (expected, 1));
        assert_eq!(windows::take(), vec![dirty; repaints]);
        let shown = if draw == 0 && local {
            vec![failed.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(news::take(), shown);
        for (n, st) in (0_u8..).zip(&near) {
            for cargo in 0..64_u8 {
                // SAFETY: As above; one field-sized load.
                let rating = unsafe { (&(**st).members.goods)[usize::from(cargo)].rating };
                let cleared = draw == 0 && n == 0;
                assert_eq!(rating, if cleared { 0 } else { 70 + 20 * n + cargo });
            }
        }
    }
    crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, earlier);
}

/// `CalcClosestTownFromTile` and `ClosestTownFromTile` on clear land: a town nearer than the
/// threshold, one of the nearest for equal distances, the next nearest once it is deleted, and
/// none without towns.
#[test]
fn the_nearest_town_is_strictly_within_the_threshold() {
    let map = TestMap::new(6, 6);
    let shared = map.shared();
    let at = |x: u32, y: u32| TileIndex::from_base(y * 64 + x);
    let towns = TestTowns::new();
    let nearest = |tile, threshold| {
        let by_distance = spatial::calc_closest_town_from_tile(shared, tile, threshold);
        let by_owner = spatial::closest_town_from_tile(shared, tile, threshold);
        assert_eq!(by_distance, by_owner);
        (!by_distance.is_null()).then(|| index(by_distance).base())
    };
    let query = at(30, 20);
    assert_eq!(nearest(query, u32::MAX), None);
    // Three towns 10 tiles away and one further.
    for (id, x, y) in [(0, 20, 20), (1, 40, 20), (2, 30, 30), (7, 60, 60)] {
        towns.add_at(id, |t| t.xy = at(x, y));
        spatial::insert(shared, TownID::from_base(id));
    }
    for threshold in [0, 1, 9, 10] {
        assert_eq!(nearest(query, threshold), None, "{threshold}");
    }
    let mut tied = vec![0, 1, 2];
    while !tied.is_empty() {
        let found = nearest(query, 11).expect("a town 10 tiles away");
        assert_eq!(nearest(query, u32::MAX), Some(found));
        tied.retain(|id| *id != found);
        spatial::remove(shared, TownID::from_base(found));
    }
    assert_eq!(nearest(query, 11), None);
    assert_eq!(nearest(query, 70), None);
    assert_eq!(nearest(query, 71), Some(7));
    assert_eq!(nearest(at(60, 60), 0), None);
    assert_eq!(nearest(at(60, 60), 1), Some(7));
    spatial::remove(shared, TownID::from_base(7));
}

/// With `economy.town_growth_rate == 0` (growth globally Off), a funded town grows while
/// `fund_buildings_months > 0` and stops growing (`TownFlag::IsGrowing` cleared, without
/// consuming the random-growth draw) on the monthly tick when `fund_buildings_months` reaches 0.
#[test]
#[expect(
    unsafe_code,
    reason = "invokes economy_towns_monthly over the fixture's live tables"
)]
fn disabled_town_growth_stops_growing_when_building_funding_expires() {
    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let economy = &settings_game().economy;
    let previous_rate = economy.town_growth_rate.get();
    economy.town_growth_rate.set(0);
    fixture.with_town(|t| {
        t.fund_buildings_months = 2;
        t.flags = TownFlags::EMPTY;
        t.goal = [0; 6];
    });
    let state = |t: &mut Town| (t.fund_buildings_months, t.flags.test(TownFlag::IsGrowing));

    // Month 1: funding decrements 2 -> 1; funded town still grows even with global growth Off.
    GAME.set(0, 0);
    // SAFETY: Live fixture tables and pool.
    unsafe { economy_towns_monthly(fixture.founding.growth, fixture.shared, 1) };
    assert_eq!(fixture.with_town(state), (1, true));

    // Month 2: funding decrements 1 -> 0; global growth == 0 guard clears IsGrowing with no draw.
    GAME.set(0, 0);
    // SAFETY: Live fixture tables and pool.
    unsafe { economy_towns_monthly(fixture.founding.growth, fixture.shared, 2) };
    assert_eq!(fixture.with_town(state), (0, false));
    assert_eq!(GAME.taken(), 0);

    // Turning global growth back on lets the same town grow again (GAME draw 0 passes chance16).
    economy.town_growth_rate.set(1);
    GAME.set(0, 0);
    // SAFETY: Live fixture tables and pool.
    unsafe { economy_towns_monthly(fixture.founding.growth, fixture.shared, 3) };
    assert_eq!(fixture.with_town(state), (0, true));

    economy.town_growth_rate.set(previous_rate);
}

/// `CmdRenameTown`, `CmdFoundTown` and `VerifyTownName`: collision on generated spelling,
/// accepting an existing town's generated spelling as a custom name, `VerifyTownName` still
/// detecting collision against that custom name after rename, duplicate custom name rejection,
/// 31-vs-32 UTF-8 char cap, and empty-name reset restoring the cached generated name.
#[test]
#[expect(
    unsafe_code,
    reason = "runs founding/rename commands over fixture tables"
)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "SPECSTR_TOWNNAME_START fits in u16 (townname.cpp)"
)]
fn cmd_rename_town_and_verify_town_name_enforce_generated_and_custom_uniqueness() {
    use super::founding::{
        CmdFoundTown, CmdRenameTown, FoundTownContext, TownSize, cmd_found_town, cmd_rename_town,
    };
    use super::names::verify_town_name;
    use super::record::get_cached_name;
    use crate::industrytype::NativeVec;
    use crate::strings_type::SPECSTR_TOWNNAME_START;
    use crate::table::strings::STR_ERROR_NAME_MUST_BE_UNIQUE;
    use crate::townname_type::{TownNameParams, TownNames};

    let stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    fixture.set_money(COMPANY, i64::MAX);
    let par = TownNameParams::new(0);
    let generated = super::names::get_town_name(&par, 0);
    fixture.with_town(|t| {
        t.townnamegrfid = 0;
        t.townnametype = SPECSTR_TOWNNAME_START.base() as u16;
        t.townnameparts = 0;
        t.name = NativeVec::new();
        t.cached_name = NativeVec::new();
    });
    let t2_id = TownID::from_base(4);
    let t2 = fixture.towns.add_at(t2_id.base(), |t| {
        t.xy = TileIndex::from_base(10 * 64 + 10);
        t.townnamegrfid = 0;
        t.townnametype = SPECSTR_TOWNNAME_START.base() as u16;
        t.townnameparts = u32::MAX;
    });
    // SAFETY: Live town record in test pool.
    let cached0 = unsafe { get_cached_name(fixture.town).bytes() };
    assert_eq!(cached0, generated.as_slice());
    let mut scratch = TownNames::default();
    // SAFETY: Live parameters, null scratch set, and non-null call-local scratch set.
    let (pool_dup, scratch_first, scratch_dup) = unsafe {
        (
            verify_town_name(0, &raw const par, ptr::null_mut()),
            verify_town_name(0, &raw const par, &raw mut scratch),
            verify_town_name(0, &raw const par, &raw mut scratch),
        )
    };
    assert_eq!((pool_dup, scratch_first, scratch_dup), (false, true, false));

    // Initialize types, house specs, and road services so `CmdFoundTown` execute builds roads/houses.
    crate::type_registry::reset_types();
    let res_svc = leak(super::resolver::ResolverServices {
        shared: fixture.shared,
        towns: fixture.founding.growth,
    });
    let saved_reg = super::resolver::exchange(res_svc);
    crate::house_definition::reset(res_svc);
    // SAFETY: Initialize building counts for `CmdFoundTown` execution.
    unsafe {
        super::resolver::initialize_building_counts(
            ptr::null_mut(),
            usize::from(crate::house::NEW_HOUSE_OFFSET),
        );
    }
    let rail = leak(crate::rail_cmd::RailCommandServices {
        command: fixture.founding.command,
        shared: fixture.shared,
        train: leak(tables::TRAIN_LEAVES),
    });
    let road_svc = leak(crate::road_cmd::RoadCommandServices {
        rail_commands: rail,
        ..crate::road_cmd::RoadCommandServices::TEST_TABLE
    });
    let mut road_cost = CommandCost::new();
    let mut road_ret = CommandCost::new();
    let road_ctx = crate::road_cmd::CommandContext {
        services: road_svc,
        cost: &raw mut road_cost,
        ret: &raw mut road_ret,
    };
    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let rename = |id: TownID, text: &[u8]| {
        let mut out = CommandCost::new();
        // SAFETY: Fixture tables and call-local cost/text.
        unsafe {
            cmd_rename_town(
                fixture.founding,
                &mut out,
                exec,
                CmdRenameTown {
                    town_id: id,
                    text: ByteSpan::of(text),
                },
            );
        }
        ObservedCost::of(&out)
    };

    // Founding with empty custom text and colliding townnameparts=0 fails uniqueness.
    let found = |tile: TileIndex, flags: DoCommandFlags, text: &[u8]| {
        let mut out = CommandCost::new();
        // SAFETY: Live fixture tables and call-local cost/text.
        let (_, id) = unsafe {
            cmd_found_town(
                FoundTownContext {
                    s: fixture.founding,
                    road: &raw const road_ctx,
                },
                &mut out,
                flags,
                CmdFoundTown {
                    tile,
                    size: TownSize::TSZ_SMALL,
                    city: false,
                    layout: TownLayout::TL_ORIGINAL,
                    random_location: false,
                    townnameparts: 0,
                    text: ByteSpan::of(text),
                },
            )
        };
        (ObservedCost::of(&out), id)
    };
    assert_eq!(
        found(
            TileIndex::from_base(20 * 64 + 20),
            DoCommandFlags::EMPTY,
            b""
        )
        .0
        .error,
        STR_ERROR_NAME_MUST_BE_UNIQUE
    );

    // Decision 3.8 positive rename: renaming another town to town 0's generated-only spelling
    // succeeds (IsUniqueTownName inspects custom names only), a duplicate custom rename fails,
    // and clearing the temporary custom name restores uniqueness before the founding check.
    assert!(rename(t2_id, &generated).succeeded());
    // SAFETY: Live town record in test pool.
    let renamed_t2 = unsafe { get_cached_name(t2).bytes() };
    assert_eq!(renamed_t2, generated.as_slice());
    assert_eq!(
        rename(TOWN, &generated).error,
        STR_ERROR_NAME_MUST_BE_UNIQUE
    );
    assert!(rename(t2_id, b"").succeeded());

    // Founding with town 0's generated spelling as custom text succeeds on a valid site
    // (`custom-generated`, Round 1 correction: IsUniqueTownName inspects custom names only),
    // while founding a second town with that same custom text fails uniqueness.
    let custom_site = TileIndex::from_base(45 * 64 + 45);
    assert!(
        found(custom_site, DoCommandFlags::EMPTY, &generated)
            .0
            .succeeded()
    );
    let (custom_exec, custom_id) = found(custom_site, exec, &generated);
    assert!(custom_exec.succeeded());
    // SAFETY: Newly founded town in live test pool.
    let cached_custom = unsafe { get_cached_name(TOWN_POOL.get(custom_id)).bytes() };
    assert_eq!(cached_custom, generated.as_slice());
    assert_eq!(
        found(
            TileIndex::from_base(45 * 64 + 15),
            DoCommandFlags::EMPTY,
            &generated
        )
        .0
        .error,
        STR_ERROR_NAME_MUST_BE_UNIQUE
    );

    // VerifyTownName still sees the collision against the custom name after renaming town 0.
    assert!(rename(TOWN, b"Custom Alpha").succeeded());
    // SAFETY: Live parameters and town records.
    let dup_after_rename = unsafe { verify_town_name(0, &raw const par, ptr::null_mut()) };
    assert!(!dup_after_rename);

    // Duplicate custom name rejected; 32-char UTF-8 rejected; 31-char UTF-8 accepted.
    assert_eq!(
        rename(t2_id, &generated).error,
        STR_ERROR_NAME_MUST_BE_UNIQUE
    );
    let bad32 = "é".repeat(32);
    let ok31 = "é".repeat(31);
    assert!(!rename(TOWN, bad32.as_bytes()).succeeded());
    assert!(rename(TOWN, ok31.as_bytes()).succeeded());
    // SAFETY: Live town record.
    let cached31 = unsafe { get_cached_name(fixture.town).bytes() };
    assert_eq!(cached31, ok31.as_bytes());

    // Empty-name reset clears custom name and restores the generated spelling.
    assert!(rename(TOWN, b"").succeeded());
    // SAFETY: Live town record.
    let cached_reset = unsafe { get_cached_name(fixture.town).bytes() };
    assert_eq!(cached_reset, generated.as_slice());
    crate::house_definition::reset(saved_reg);
    super::resolver::exchange(saved_reg);
}

/// `CmdDeleteTown`: vetoes for non-oilrig stations, failed oilrig clears (leaving the oilrig
/// industry alive), waypoints and depots; owned town road bridge cleared before adjacent town
/// road; subsidy deletion; cargo-packet source invalidation; object rehoming vs final-town
/// object deletion; and `TownID` slot reuse.
#[test]
#[expect(
    unsafe_code,
    reason = "drives cmd_delete_town over live test pools and map"
)]
fn cmd_delete_town_enforces_oilrig_station_waypoint_depot_bridge_and_dependency_cleanup() {
    use super::commands::{CmdDeleteTown, cmd_delete_town};
    use super::founding::{CmdFoundTown, FoundTownContext, TownSize, cmd_found_town};
    use crate::airport::AirportTypes;
    use crate::base_station_base;
    use crate::cargo_storage::CargoPacket;
    use crate::cargopacket::CARGOPACKET_POOL;
    use crate::depot_base::fixture::TestDepots;
    use crate::industry::INDUSTRY_POOL;
    use crate::industry::record::fixture::TestIndustries;
    use crate::object_base::OBJECT_POOL;
    use crate::object_base::fixture::TestObjects;
    use crate::object_type::ObjectType;
    use crate::source_type::{Source, SourceType};
    use crate::station_base::Airport;
    use crate::station_type::{StationFacilities, StationFacility, StationID};
    use crate::subsidy_base::{SUBSIDY_POOL, fixture::TestSubsidies};
    use crate::tilearea::TileArea;
    use crate::water_map::WaterClass;

    let mut stations = TestStations::new();
    let fixture = Fixture::new(&stations);
    let depots = TestDepots::new();
    let industries = TestIndustries::new();
    let subsidies = TestSubsidies::new();
    let objects = TestObjects::new();

    // Wire real tile owners (objects, stations, tunnel_bridge) and house specs for CmdFoundTown.
    crate::type_registry::reset_types();
    let res_svc = leak(super::resolver::ResolverServices {
        shared: fixture.shared,
        towns: fixture.founding.growth,
    });
    let saved_reg = super::resolver::exchange(res_svc);
    crate::house_definition::reset(res_svc);
    // SAFETY: Initialize building counts for CmdFoundTown slot reuse.
    unsafe {
        super::resolver::initialize_building_counts(
            ptr::null_mut(),
            usize::from(crate::house::NEW_HOUSE_OFFSET),
        );
    }
    let rail = leak(crate::rail_cmd::RailCommandServices {
        command: fixture.founding.command,
        shared: fixture.shared,
        train: leak(tables::TRAIN_LEAVES),
    });
    let road_svc = leak(crate::road_cmd::RoadCommandServices {
        rail_commands: rail,
        ..crate::road_cmd::RoadCommandServices::TEST_TABLE
    });
    let water_cmd = leak(crate::water_cmd::WaterCommandServices {
        command: fixture.founding.command,
        rail,
        shared: fixture.shared,
        water: water_services(),
    });
    // SAFETY: Fixture's live object services hold its company table.
    let company_svc = unsafe { (*fixture.commands.objects).company };
    let tunnel_bridge = leak(crate::tunnelbridge_cmd::TunnelBridgeServices {
        company: company_svc,
        objects: fixture.commands.objects,
        rail,
        road: road_svc,
        water: water_cmd,
    });
    STATIONS.set(leak(crate::station_cmd::CommandServicesTable {
        command: fixture.founding.command,
        shared: fixture.shared,
        ..tables::STATION_COMMANDS
    }));
    let owners = leak(crate::tile_owner::Services {
        objects: fixture.commands.objects,
        rail,
        shared: fixture.shared,
        station: STATIONS.get(),
        tunnel_bridge,
        water: water_cmd,
        ..crate::tile_owner::Services::TEST_TABLE
    });
    LANDSCAPE.set(leak(crate::landscape_cmd::LandscapeServices {
        commands: fixture.founding.command,
        shared: fixture.shared,
        tile_procs: leak(crate::landscape_cmd::TileServices {
            owners,
            ..tables::LANDSCAPE_TILES
        }),
    }));

    // Replace default slot 3 with two towns at slots 0 and 1 so we also verify slot reuse.
    TOWN_POOL.clean();
    let t0_id = TownID::from_base(0);
    let t1_id = TownID::from_base(1);
    let t0 = fixture.towns.add_at(0, |t| t.xy = CENTRE);
    let t1 = fixture
        .towns
        .add_at(1, |t| t.xy = TileIndex::from_base(10 * 64 + 10));
    spatial::rebuild_town_kdtree(fixture.shared);
    crate::session::set_game_mode(GameMode::GM_EDITOR);
    set_current_company(CompanyID::OWNER_NONE);

    let exec = DoCommandFlags::from_element(DoCommandFlag::Execute);
    let try_delete = |town_id: TownID| {
        let mut out = CommandCost::new();
        // SAFETY: Live fixture tables and cost record.
        unsafe {
            cmd_delete_town(fixture.commands, &mut out, exec, CmdDeleteTown { town_id });
        };
        ObservedCost::of(&out)
    };

    let world = crate::map_func::World::new(fixture.shared);

    // 1. Non-oilrig station veto: fails with CMD_ERROR without calling `clear_command`.
    CLEAR_CALLS.set(0);
    let st_id = StationID::from_base(0);
    stations.add(st_id, |s| {
        base_station_base::set_town(s, t0);
        base_station_base::set_facilities(
            s,
            StationFacilities::from_element(StationFacility::Train),
        );
    });
    let train_veto = try_delete(t0_id);
    assert!(!train_veto.succeeded());
    assert_eq!(train_veto.error, StringID::INVALID_STRING_ID);
    assert_eq!(CLEAR_CALLS.get(), 0);
    stations.remove(st_id);

    // 2. Real oilrig station + industry tiles: `delete_town` invokes `clear_command` ->
    // production `station_cmd::clear_tile_station` on the `StationType::Oilrig` tile, which
    // refuses and leaves both the oilrig industry and station tiles intact.
    CLEAR_CALLS.set(0);
    let rig_tile = TileIndex::from_base(5 * 64 + 5);
    let rig_ind_tile = TileIndex::from_base(6 * 64 + 5);
    let ind = industries.add_at(0, |i| {
        i.location = TileArea {
            tile: rig_tile,
            w: 1,
            h: 2,
        };
        i.town = t0;
    });
    world.make_oilrig(rig_tile, st_id, WaterClass::Sea);
    world.make_industry(
        rig_ind_tile,
        crate::industry_type::IndustryID::from_base(0),
        crate::industry_type::IndustryGfx::from_base(24),
        0,
        WaterClass::Sea,
    );
    stations.add(st_id, |s| {
        base_station_base::set_town(s, t0);
        base_station_base::set_facilities(
            s,
            StationFacilities::from_element(StationFacility::Airport),
        );
        base_station_base::set_industry(s, ind);
        Airport::set_area(
            s,
            TileArea {
                tile: rig_tile,
                w: 1,
                h: 1,
            },
        );
        Airport::set_type(s, AirportTypes::AT_OILRIG.to_underlying());
    });
    let oilrig_veto = try_delete(t0_id);
    assert!(!oilrig_veto.succeeded());
    assert_eq!(CLEAR_CALLS.get(), 1);
    assert_eq!(INDUSTRY_POOL.num_items(), 1);
    assert_eq!(world.kind(rig_tile), TileType::MP_STATION);
    assert_eq!(world.kind(rig_ind_tile), TileType::MP_INDUSTRY);
    stations.remove(st_id);
    INDUSTRY_POOL.clean();
    world.set_tile_type(rig_tile, TileType::MP_CLEAR);
    world.set_tile_type(rig_ind_tile, TileType::MP_CLEAR);

    // 3. Waypoint veto.
    stations.add(st_id, |s| {
        base_station_base::set_town(s, t0);
        base_station_base::set_facilities(
            s,
            StationFacilities::from_element(StationFacility::Waypoint),
        );
    });
    assert!(!try_delete(t0_id).succeeded());
    stations.remove(st_id);

    // 4. Depot veto.
    let dep = depots.add_at(0, |d| {
        d.xy = TileIndex::from_base(20 * 64 + 20);
        d.town = t0;
    });
    assert!(!try_delete(t0_id).succeeded());
    dep.set_town(ptr::null_mut());

    // 5. Owned road bridge + adjacent town road, statue + regular object, subsidies, cargo packet.
    let adj_road = TileIndex::from_base(27 * 64 + 32);
    let bridge_n = TileIndex::from_base(28 * 64 + 32);
    let bridge_mid = TileIndex::from_base(29 * 64 + 32);
    let bridge_s = TileIndex::from_base(30 * 64 + 32);
    world.make_road_normal(
        adj_road,
        crate::road_map::MakeRoadNormal {
            bits: RoadBits::ROAD_Y,
            road_rt: RoadType::ROADTYPE_ROAD,
            tram_rt: RoadType::INVALID_ROADTYPE,
            town: t0_id,
            road: Owner::OWNER_TOWN,
            tram: Owner::OWNER_NONE,
        },
    );
    for (tile, d) in [
        (bridge_n, DiagDirection::DIAGDIR_SE),
        (bridge_s, DiagDirection::DIAGDIR_NW),
    ] {
        world.make_road_bridge_ramp(
            tile,
            crate::bridge_map::MakeRoadBridgeRamp {
                o: Owner::OWNER_TOWN,
                owner_road: Owner::OWNER_TOWN,
                owner_tram: Owner::OWNER_NONE,
                bridgetype: 0,
                d,
                road_rt: RoadType::ROADTYPE_ROAD,
                tram_rt: RoadType::INVALID_ROADTYPE,
            },
        );
    }
    world.set_bridge_middle(bridge_mid, crate::direction_type::Axis::AXIS_Y);
    let statue_tile = TileIndex::from_base(32 * 64 + 33);
    let obj_tile = TileIndex::from_base(32 * 64 + 34);
    let statue = objects.add(|o| {
        o.r#type = ObjectType::OBJECT_STATUE;
        o.town = t0;
        o.location.tile = statue_tile;
        o.location.w = 1;
        o.location.h = 1;
    });
    let regular = objects.add(|o| {
        o.r#type = ObjectType::OBJECT_OWNED_LAND;
        o.town = t0;
        o.location.tile = obj_tile;
        o.location.w = 1;
        o.location.h = 1;
    });
    for (tile, idx) in [(statue_tile, statue.index()), (obj_tile, regular.index())] {
        world.make_object(tile, Owner::OWNER_NONE, idx, WaterClass::Invalid, 0);
    }
    let sub_t0 = subsidies.add_at(0, |s| {
        s.src = Source::town(t0_id);
        s.dst = Source::town(t1_id);
    });
    let sub_t1 = subsidies.add_at(1, |s| {
        s.src = Source::town(t1_id);
        s.dst = Source::town(t1_id);
    });
    assert!(!sub_t0.is_null() && !sub_t1.is_null());
    assert!(CARGOPACKET_POOL.can_allocate(1));
    let pkt = CARGOPACKET_POOL.allocate(|index| {
        let mut cp = CargoPacket::new(index);
        cp.source_type = SourceType::Town.to_underlying();
        cp.source_id = t0_id.base();
        cp
    });

    assert!(try_delete(t0_id).succeeded());
    assert!(TOWN_POOL.get_if_valid(t0_id).is_none());
    assert_eq!(world.kind(bridge_n), TileType::MP_CLEAR);
    assert_eq!(world.kind(bridge_s), TileType::MP_CLEAR);
    assert_eq!(world.kind(adj_road), TileType::MP_CLEAR);
    assert_eq!(world.kind(statue_tile), TileType::MP_CLEAR);
    assert_eq!(world.kind(obj_tile), TileType::MP_OBJECT);
    assert_eq!(regular.town(), t1);
    assert_eq!(SUBSIDY_POOL.num_items(), 1);
    assert!(
        SUBSIDY_POOL
            .get_if_valid(crate::subsidy_type::SubsidyID::from_base(1))
            .is_some()
    );
    // SAFETY: Live test packet before cleanup.
    assert_eq!(unsafe { (*pkt).source_id }, Source::Invalid.base());
    CARGOPACKET_POOL.clean();

    // Slot 0 is reclaimed through production `CmdFoundTown`.
    let mut road_cost = CommandCost::new();
    let mut road_ret = CommandCost::new();
    let road_ctx = crate::road_cmd::CommandContext {
        services: road_svc,
        cost: &raw mut road_cost,
        ret: &raw mut road_ret,
    };
    let mut reuse_cost = CommandCost::new();
    // SAFETY: Live fixture tables and call-local cost/text.
    let (_, reused_id) = unsafe {
        cmd_found_town(
            FoundTownContext {
                s: fixture.founding,
                road: &raw const road_ctx,
            },
            &mut reuse_cost,
            exec,
            CmdFoundTown {
                tile: TileIndex::from_base(45 * 64 + 45),
                size: TownSize::TSZ_SMALL,
                city: false,
                layout: TownLayout::TL_ORIGINAL,
                random_location: false,
                townnameparts: 0,
                text: ByteSpan::of(b"Reused town"),
            },
        )
    };
    assert!(reuse_cost.succeeded());
    assert_eq!(reused_id, t0_id);

    // Delete reused town, then delete final remaining town t1: regular object must also be cleared.
    assert!(try_delete(t0_id).succeeded());
    assert!(try_delete(t1_id).succeeded());
    assert_eq!((TOWN_POOL.num_items(), OBJECT_POOL.num_items()), (0, 0));
    assert_eq!(world.kind(obj_tile), TileType::MP_CLEAR);
    crate::house_definition::reset(saved_reg);
    super::resolver::exchange(saved_reg);
}
