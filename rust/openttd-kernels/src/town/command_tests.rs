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
    if CLEAR_FAILS.get() {
        LANDSCAPE_FAIL.get()
    } else {
        LANDSCAPE.get()
    }
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATIONS.get()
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
    companies: &'static mut TestCompanies,
    town: *mut Town,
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
        let companies = TestCompanies::new().leak();
        for id in [COMPANY, RIVAL] {
            companies.add(id, |c| c.finances.clear_limit = u32::MAX);
        }
        let identity = companies.identity(&tables::COMPANY_IDENTITY);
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
                s.road_commands = super::commands::fixture::road_commands;
            })
            .with_movement();
        crate::viewport::testing::bind();
        let shared: &'static Services = leak(*map.shared());
        let finance = leak(crate::company::FinanceServices {
            pool: companies.slot(),
        });
        let command = leak(crate::services::CommandServices {
            finance,
            landscape_commands,
            shared,
            ..tables::COMMANDS
        });
        let mut owners = crate::tile_owner::Services::TEST_TABLE;
        owners.shared = shared;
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
        let growth = leak(Leaves {
            houses: leak(house::HouseServices { commands: command }),
        });
        STATIONS.set(leak(crate::station_cmd::CommandServicesTable {
            shared,
            command,
            ..tables::STATION_COMMANDS
        }));
        let objects = leak(crate::objects::ObjectServices {
            command,
            company: leak(crate::company::Services {
                finance,
                identity,
                shared,
                ..tables::COMPANY
            }),
            resolver: ptr::null(),
            shared,
            towns: growth,
        });
        let _ = deletion_commands(shared);
        let founding: &'static FoundingServices = leak(FoundingServices {
            shared,
            growth,
            command,
            commands,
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
                cmd_town_set_text(s, out, flags, CmdTownSetText { town_id, text });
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
