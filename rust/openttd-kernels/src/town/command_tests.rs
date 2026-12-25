/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The town commands of `town_cmd.cpp` over the production pools: the deity's commands, the
//! actions a company can afford, the search for a statue's site, bribes, and the nearest town.
//! Every test holds `GLOBAL_LOCK`, which serializes the town pool, the prices and the cheats.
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
use crate::economy_type::{ExpensesType, Price};
use crate::map_func::fixture::TestMap;
use crate::news_func::testing as news;
use crate::services::{ByteSpan, CommandCost};
use crate::table::strings::{STR_ERROR_BRIBE_FAILED, STR_ERROR_STATUE_NO_SUITABLE_PLACE};
use crate::test_kit::{
    FAKE_COMMAND_COSTS, FakeCost, RecordedCost, TestCompanies, TestStations, leak,
};
use crate::test_tables::{self as tables, noop0, noop1, unreachable1};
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
    pub(super) static CURRENT: Cell<u8> = const { Cell::new(0) };
    static LOCAL: Cell<bool> = const { Cell::new(true) };
    static FUND_ROADS: Cell<bool> = const { Cell::new(true) };
    static FUND_BUILDINGS: Cell<bool> = const { Cell::new(true) };
    static RIGHTS: Cell<bool> = const { Cell::new(true) };
    static BRIBE: Cell<bool> = const { Cell::new(true) };
    pub(super) static EDITOR: Cell<bool> = const { Cell::new(false) };
    pub(super) static DRAW: Cell<u32> = const { Cell::new(0) };
    pub(super) static DRAWS: Cell<u32> = const { Cell::new(0) };
    /// Whether every landscape clearance fails.
    pub(super) static CLEAR_FAILS: Cell<bool> = const { Cell::new(false) };
    static COMMANDS: Cell<*const CommandServices> = const { Cell::new(ptr::null()) };
    static STATIONS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(ptr::null()) };
    static IDENTITY: Cell<*const crate::company_identity::Services> =
        const { Cell::new(ptr::null()) };
    static LANDSCAPE: Cell<*const crate::landscape_cmd::LandscapeServices> =
        const { Cell::new(ptr::null()) };
}
extern "C" fn current_company() -> u8 {
    CURRENT.get()
}
extern "C" fn set_current_company(company: u8) {
    CURRENT.set(company);
}
extern "C" fn local_company() -> bool {
    LOCAL.get()
}
extern "C" fn fund_roads() -> bool {
    FUND_ROADS.get()
}
extern "C" fn fund_buildings() -> bool {
    FUND_BUILDINGS.get()
}
extern "C" fn exclusive_rights() -> bool {
    RIGHTS.get()
}
extern "C" fn bribe() -> bool {
    BRIBE.get()
}
extern "C" fn editor() -> bool {
    EDITOR.get()
}
extern "C" fn random(_: *mut c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    DRAW.get()
}
extern "C" fn company_identity() -> *const crate::company_identity::Services {
    IDENTITY.get()
}
extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
    LANDSCAPE.get()
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATIONS.get()
}
extern "C" fn commands() -> *const CommandServices {
    COMMANDS.get()
}
extern "C" fn exchange_company(company: u32) -> u32 {
    u32::from(CURRENT.replace(company.to_le_bytes()[0]))
}
extern "C" fn exchange_generating(generating: bool) -> bool {
    let previous = crate::genworld::generating();
    crate::genworld::set_generating(generating);
    previous
}
/// `cost.AddCost(ret)` of a landscape clearance.
extern "C" fn clearance_cost(cost: *mut CommandCost, ret: *mut CommandCost) {
    if CLEAR_FAILS.get() {
        (FAKE_COMMAND_COSTS.error)(ret, 1);
    }
    (FAKE_COMMAND_COSTS.add)(cost, ret);
}
extern "C" fn utf8_length(_: *const u8, size: usize) -> usize {
    size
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
    /// The tables, with `stations` as the station pool. The caller holds `GLOBAL_LOCK`.
    #[expect(unsafe_code, reason = "copies the deletion fixture's leaked tables")]
    pub(super) fn new(stations: &TestStations) -> Self {
        CURRENT.set(COMPANY.base());
        for on in [&LOCAL, &FUND_ROADS, &FUND_BUILDINGS, &RIGHTS, &BRIBE] {
            on.set(true);
        }
        EDITOR.set(false);
        CLEAR_FAILS.set(false);
        DRAWS.set(0);
        let companies = TestCompanies::new().leak();
        for id in [COMPANY, RIVAL] {
            companies.add(id, |c| c.finances.clear_limit = u32::MAX);
        }
        let identity = companies.identity(&tables::COMPANY_IDENTITY);
        IDENTITY.set(identity);
        let settings = leak(crate::settings_type::SettingAddresses {
            infinite_money: leak(false),
            town_growth_rate: leak(1),
            town_name: leak(0),
            larger_towns: leak(4),
            found_town: leak(crate::town_type::TownFounding::TF_CUSTOM_LAYOUT.to_underlying()),
            build_on_slopes: leak(true),
            allow_town_level_crossings: leak(true),
            number_towns: super::founding_tests::DENSITY.with(Cell::as_ptr),
            ..crate::settings_type::SettingAddresses::NULL
        });
        let map = TestMap::new(6, 6).with_shared(|s| {
            s.current_company = current_company;
            s.company_identity = company_identity;
            s.random = random;
            s.settings = settings;
            s.station_pool = stations.slot();
            s.mark_dirty = noop1;
            s.water_services = water_services;
            s.station_commands = station_commands;
            s.utf8_length = utf8_length;
            s.road_commands = super::commands::fixture::road_commands;
            s.sprite_groups = super::commands::fixture::sprite_groups;
            s.screen_dirty = noop0;
        });
        let shared: &'static Services = leak(*map.shared());
        let finance = leak(crate::company::FinanceServices {
            set_current_company,
            pool: companies.slot(),
            ..tables::FINANCE
        });
        let command = leak(crate::services::CommandServices {
            cost: &FAKE_COMMAND_COSTS,
            finance,
            landscape_commands,
            shared,
            ..tables::COMMANDS
        });
        let mut owners = crate::tile_owner::Services::TEST_TABLE;
        owners.shared = shared;
        LANDSCAPE.set(leak(crate::landscape_cmd::LandscapeServices {
            commands: command,
            costs: leak(crate::services::CommandCostServices {
                add: clearance_cost,
                ..FAKE_COMMAND_COSTS
            }),
            shared,
            tile_procs: leak(crate::landscape_cmd::TileServices {
                owners: leak(owners),
                ..tables::LANDSCAPE_TILES
            }),
            ..tables::LANDSCAPE
        }));
        let growth = leak(Leaves {
            shared,
            environment: crate::services::EnvironmentServices {
                editor,
                ..tables::TOWN_LEAVES.environment
            },
            climate: tables::const_default0,
            exchange_company,
            update_virt: noop1,
            houses: leak(house::HouseServices {
                commands: command,
                cost: &FAKE_COMMAND_COSTS,
                ..house::HouseServices::TEST_TABLE
            }),
            ..tables::TOWN_LEAVES
        });
        STATIONS.set(leak(crate::station_cmd::CommandServicesTable {
            shared,
            cost: &FAKE_COMMAND_COSTS,
            command,
            ..tables::STATION_COMMANDS
        }));
        let objects = leak(crate::objects::ObjectServices {
            command,
            company: leak(crate::company::Services {
                cost: &FAKE_COMMAND_COSTS,
                finance,
                identity,
                shared,
                ..tables::COMPANY
            }),
            cost: &FAKE_COMMAND_COSTS,
            resolver: ptr::null(),
            shared,
            towns: growth,
        });
        let base = deletion_commands(shared, noop0, unreachable1);
        // SAFETY: The deletion fixture's leaked tables; each copy ends here.
        let founding = unsafe { &*base.founding };
        let founding: &'static FoundingServices = leak(FoundingServices {
            shared,
            growth,
            cost: &FAKE_COMMAND_COSTS,
            command,
            commands,
            exchange_generating,
            assert_random_context: noop0,
            ..*founding
        });
        let commands = leak(CommandServices {
            founding,
            objects,
            subsidies: base.subsidies,
            fund_roads,
            fund_buildings,
            exclusive_rights,
            bribe,
            invalidate_view: noop1,
            clock: ptr::null(),
            local_company,
            remove_town_sign: noop1,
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
        command: impl Fn(DoCommandFlags, *mut CommandCost),
        state: impl Fn(&mut Town) -> S,
    ) -> RecordedCost {
        let before = (self.with_town(&state), DRAWS.get());
        let test = FakeCost::new();
        command(DoCommandFlags::EMPTY, test.as_ptr());
        assert_eq!((self.with_town(&state), DRAWS.get()), before, "a test run");
        let execute = FakeCost::new();
        command(
            DoCommandFlags::from_element(DoCommandFlag::Execute),
            execute.as_ptr(),
        );
        assert_eq!(execute.state(), test.state());
        execute.state()
    }
    #[expect(unsafe_code, reason = "the fixture's live tables")]
    fn action<S: PartialEq + std::fmt::Debug>(
        &self,
        action: TownAction,
        state: impl Fn(&mut Town) -> S,
    ) -> RecordedCost {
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
pub(super) fn lock() -> std::sync::MutexGuard<'static, ()> {
    super::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// `CMD_ERROR`.
pub(super) fn cmd_error() -> RecordedCost {
    RecordedCost {
        failed: true,
        ..RecordedCost::default()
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
    let _guard = lock();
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
        let out = FakeCost::new();
        // SAFETY: As above; a test run reads no road context.
        unsafe { cmd_expand_town(s, ptr::null(), out.as_ptr(), DoCommandFlags::EMPTY, cmd) };
        out.state()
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
    CURRENT.set(CompanyID::OWNER_DEITY.base());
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

    let done = RecordedCost::default();
    assert_eq!(expand(TOWN, buildings), done);
    // The scenario editor expands a town for any company.
    CURRENT.set(COMPANY.base());
    EDITOR.set(true);
    assert_eq!(expand(TOWN, buildings), done);
    EDITOR.set(false);
    CURRENT.set(CompanyID::OWNER_DEITY.base());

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
    let _guard = lock();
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
    for (setting, without) in [
        (&FUND_ROADS, !(1 << 3)),
        (&FUND_BUILDINGS, !(1 << 5)),
        (&RIGHTS, !(1 << 6)),
        (&BRIBE, !(1 << 7)),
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
    BRIBE.set(false);
    assert_eq!(fixture.mask(COMPANY), 0x6F);
    BRIBE.set(true);

    // The rival's best rating: no bribe without rights, nor while the current company has them.
    fixture.with_town(|t| t.ratings[1] = 800);
    assert_eq!(fixture.mask(RIVAL), 0x7F);
    fixture.with_town(|t| (t.exclusivity, t.exclusive_counter) = (COMPANY, 12));
    assert_eq!(fixture.mask(RIVAL), 0x3F);
    CURRENT.set(RIVAL.base());
    assert_eq!(fixture.mask(RIVAL), 0xBF);
    fixture.with_town(|t| t.ratings[1] = 799);
    CURRENT.set(COMPANY.base());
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
        RecordedCost {
            cost: PRICES[5],
            expense: ExpensesType::EXPENSES_OTHER,
            ..RecordedCost::default()
        }
    );
    assert_eq!(fixture.with_town(funded).0, 3);
    assert_eq!(DRAWS.get(), 0);
    crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, earlier);
}

/// `TownActionBuildStatue`: no site while a road covers each of the 81 tiles, and the last tile
/// of the spiral once it alone is clear. The statue belongs to the company and the town, and
/// `BuildObject`'s one tile takes the only draw.
#[test]
fn a_statue_takes_the_last_tile_of_the_search() {
    let _guard = lock();
    let earlier = crate::economy_func::tests::set_price(Price::PR_TOWN_ACTION, 1000);
    crate::newgrf_object::reset_objects();
    let _objects = crate::object_base::fixture::TestObjects::new();
    let stations = TestStations::new();
    let mut fixture = Fixture::new(&stations);
    fixture.set_money(COMPANY, i64::MAX);
    DRAW.set(0x5A);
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
        RecordedCost {
            failed: true,
            error: STR_ERROR_STATUE_NO_SUITABLE_PLACE,
            ..RecordedCost::default()
        }
    );
    assert_eq!((DRAWS.get(), fixture.with_town(statues).base()), (0, 0));

    let last = sites[80];
    fixture.map.set_tile_type(last, TileType::MP_CLEAR);
    assert_eq!(
        fixture.action(TownAction::BuildStatue, statues),
        RecordedCost {
            cost: 187,
            expense: ExpensesType::EXPENSES_OTHER,
            ..RecordedCost::default()
        }
    );
    assert_eq!((DRAWS.get(), fixture.with_town(statues).base()), (1, 1));
    assert_eq!(CURRENT.get(), COMPANY.base());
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
    let _guard = lock();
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
        DRAW.set(draw);
        DRAWS.set(0);
        windows::take();
        news::take();
        assert!(fixture.action(TownAction::Bribe, state).succeeded());
        assert_eq!((fixture.with_town(state), DRAWS.get()), (expected, 1));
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
    let _guard = lock();
    let map =
        TestMap::new(6, 6).with_shared(|s| s.kdtree_partition = crate::kdtree::test_partition);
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
