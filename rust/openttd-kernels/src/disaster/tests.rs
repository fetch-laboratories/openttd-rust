/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
//! Tests of `disaster.rs`. Their unsafe items reach the fixture tables the tests leak, which
//! live for the process, and the costs the command builds in its own storage.
use super::{DisasterVehicle, Services, Tables};
use crate::company_func::{current_company, set_current_company};
use crate::company_type::{CompanyID, Owner};
use crate::direction_type::{DiagDirection, Direction};
use crate::map_func::fixture;
use crate::random_func::testing::GAME;
use crate::services::{CommandCost, Services as Shared};
use crate::settings_type::settings_game;
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle::VehicleRef;
use crate::vehicle::viewport::testing::{Entry, bind_with_screen, observe_updates};
use crate::vehicle_type::VehicleType;
use std::cell::{Cell, RefCell};
use std::ptr;

#[cfg(test)]
thread_local! {
    static FAILED_ASSERTIONS: Cell<u32> = const { Cell::new(0) };
}
extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED_ASSERTIONS.set(FAILED_ASSERTIONS.get() + 1);
}
#[cfg(test)]
thread_local! {
    static RESOLVER: &'static crate::newgrf_vehicle::Services =
        leak(crate::newgrf_vehicle::TEST_TABLE);
    static POST: &'static crate::command_post::Services = leak(crate::command_post::Services {
        command: commands,
        ..crate::test_tables::COMMAND_POST
    });
}
fn newgrf() -> *const crate::newgrf_vehicle::Services {
    RESOLVER.with(|r| *r)
}

use crate::test_kit::leak;

/// The vehicle table of the disaster vehicles.
fn vehicles() -> &'static crate::vehicle::VehicleServices {
    leak(crate::vehicle::VehicleServices {
        newgrf: newgrf(),
        maintenance: leak(crate::vehicle::maintenance::Services {
            ..crate::test_tables::MAINTENANCE
        }),
        ..crate::test_tables::VEHICLE
    })
}

/// A 64 by 64 map with every tile of `kind`, installed for this thread.
fn install_map(kind: TileType, m1: u8) {
    fixture::install(6, 4096, 4096, true, |base, _| {
        for tile in base {
            (tile.r#type, tile.m1) = (kind.to_underlying() << 4, m1);
        }
    });
}

/// The submarine test's service table: the shared table over this thread's map, and the
/// vehicle table with its resolver and maintenance links, all leaked; its other links are
/// null.
fn submarine_services() -> &'static Services {
    let mut shared = crate::services::fixture();
    shared.map = fixture::statics();
    leak(Services {
        shared: leak(shared),
        vehicles: vehicles(),
        ..crate::test_tables::DISASTER
    })
}

/// A disaster vehicle record, which the test leaks.
#[expect(unsafe_code, reason = "writes the test vehicle's fresh record")]
fn disaster_vehicle() -> DisasterVehicle {
    let record =
        crate::vehicle_base::VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_DISASTER);
    crate::raw_field::write_field!(record, index, crate::vehicle_type::VehicleID::from_base(0));
    DisasterVehicle::of(VehicleRef::of(record))
}

/// A submarine on row 0 of a 64x64 sea heading north-west. Pinned `disaster_vehicle.cpp:685`
/// adds `TileOffsByDiagDir` by hand, so at the native `_DEBUG` projection the step leaves the
/// map without an assertion, `IsValidTile` rejects it and the submarine turns where it is.
/// A step that wrapped to row 63, or that `TileAdd` let through, would reach sea, and the
/// random source fails `Chance16(1, 90)`, so a submarine that took it would move.
#[test]
#[allow(unsafe_code)]
fn submarine_leaves_row_zero_without_assertion_under_native_debug() {
    crate::services_assert::isolate_test!(isolate_test_check, record_assertion);
    install_map(TileType::MP_WATER, Owner::OWNER_WATER.base());
    // SAFETY: The small submarine's tick reaches only the shared and vehicle tables and the
    // vehicle table's resolver and maintenance links, which the fixture leaks.
    let t = unsafe { Tables::new(submarine_services()) };
    let v = disaster_vehicle();
    v.v.set_subtype(crate::disaster_vehicle::DisasterSubType::ST_SMALL_SUBMARINE.to_underlying());
    v.v.set_tile(TileIndex::from_base(10)); // (10, 0)
    v.v.set_direction(Direction::DIR_NW);
    v.v.set_tick_counter(0); // Incremented to an odd tick, which moves.
    GAME.set(0xFFFF, 0);
    FAILED_ASSERTIONS.set(0);
    let alive = crate::map_func::with_native_debug(true, || super::tick(&t, v));
    assert!(alive);
    assert_eq!(FAILED_ASSERTIONS.get(), 0);
    assert_eq!(
        v.v.tile(),
        TileIndex::from_base(10),
        "the submarine stays where it is"
    );
    // One draw: the turn. Random bit 0 is set: DIRDIFF_90RIGHT turns north-west to north-east.
    assert_eq!(GAME.taken(), 1);
    assert_eq!(v.v.direction(), Direction::DIR_NE);
    assert_eq!(v.v.age().base(), 1);
    // The same step through TileAdd fails the y and wrap assertions.
    crate::map_func::with_native_debug(true, || {
        let _ = t
            .world()
            .dimensions
            .tile_add_by_diag_dir(TileIndex::from_base(10), DiagDirection::DIAGDIR_NW);
    });
    assert_eq!(FAILED_ASSERTIONS.get(), 2);
}

/// `_disaster_delay` is one process-wide counter: a serialized worker thread sees and
/// writes the same storage as the thread that started it.
#[test]
#[allow(unsafe_code)]
fn disaster_delay_is_process_wide_across_serialized_threads() {
    let address = super::disaster_delay_storage() as usize;
    // SAFETY: The worker runs after this access and is joined before the next.
    unsafe {
        (address as *mut u16).write(41);
    }
    std::thread::spawn(move || {
        let worker = super::disaster_delay_storage();
        assert_eq!(worker as usize, address);
        // SAFETY: As above.
        unsafe {
            assert_eq!(worker.read(), 41);
            worker.write(73);
        }
    })
    .join()
    .unwrap();
    // SAFETY: As above.
    unsafe {
        assert_eq!((address as *const u16).read(), 73);
    }
}

/// One effect `DisasterClearSquare` and the command it runs have, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    /// A run of the landscape command's clear, with the current company of that run and the
    /// signal buffer's queued block ends at that point.
    Clear {
        tile: TileIndex,
        company: CompanyID,
        queued: u32,
    },
    /// `DoClearSquare`'s redraw of the tile that `MakeClear` made clear: the executed clear's
    /// body, which the clear-ground procedure reaches only under `DoCommandFlag::Execute`.
    Cleared(TileIndex),
}

#[cfg(test)]
thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static SHARED_TABLE: Cell<*const Shared> = const { Cell::new(ptr::null()) };
    static VEHICLES: RefCell<crate::test_kit::TestVehicles> =
        RefCell::new(crate::test_kit::TestVehicles::new());
    static CLEARING: Cell<TileIndex> = const { Cell::new(TileIndex::from_base(0)) };
    static COMMAND_COST: Cell<*mut CommandCost> = const { Cell::new(ptr::null_mut()) };
    static IDENTITY: Cell<*const crate::company_identity::Services> = const { Cell::new(ptr::null()) };
}
fn event(e: Event) {
    EVENTS.with_borrow_mut(|events| events.push(e));
}
fn take_events() -> Vec<Event> {
    EVENTS.with_borrow_mut(std::mem::take)
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    static WATER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *WATER.get_or_init(|| ptr::from_ref(leak(crate::water::fixture())) as usize)
        as *const crate::water::WaterServices
}
/// The tile the test's landscape command clears.
fn clearing() -> TileIndex {
    CLEARING.get()
}
/// The landscape command's `CommandCost cost(EXPENSES_CONSTRUCTION)`, the first operation of
/// each run of `CmdLandscapeClear`, and the tile procedure's own. The command's result, the
/// first one of the clear, records the run with the current company and makes the tile clear
/// grass: the fixture supplies no house or rail procedure, so the body reaches the real
/// clear-ground procedure in their place, with the flags the command passes it.
#[expect(
    unsafe_code,
    reason = "reads the shared table and writes the command cost"
)]
extern "C" fn landscape_expense_money(cost: *mut CommandCost, expense: u8, _: i64) {
    if COMMAND_COST.get().is_null() {
        COMMAND_COST.set(cost);
    }
    if cost != COMMAND_COST.get() {
        (crate::test_kit::FAKE_COMMAND_COSTS.expense_money)(cost, expense, 0);
        return;
    }
    let tile = clearing();
    event(Event::Clear {
        tile,
        company: current_company(),
        queued: crate::signal::queued_blocks(),
    });
    // SAFETY: The test's shared table outlives the command.
    let shared = unsafe { &*SHARED_TABLE.get() };
    crate::tile_map::set_tile_type(
        &crate::map_func::World::new(shared),
        tile,
        TileType::MP_CLEAR,
        || false,
    );
    (crate::test_kit::FAKE_COMMAND_COSTS.expense_money)(cost, expense, 0);
}
/// `MarkTileDirtyByTile` of the executed clear's `DoClearSquare`, right after its `MakeClear`,
/// which gives the tile to nobody. It records the clear and releases the disasters targeting
/// industry 7, as an industry deletion nested in the executed clear would.
#[expect(unsafe_code, reason = "reads the shared table")]
fn mark_dirty(tile: TileIndex) {
    // SAFETY: The test's shared table outlives the command.
    let shared = unsafe { &*SHARED_TABLE.get() };
    let world = crate::map_func::World::new(shared);
    assert!(world.is_tile_type(tile, TileType::MP_CLEAR));
    assert!(world.is_tile_owner(tile, Owner::OWNER_NONE));
    event(Event::Cleared(tile));
    super::release_disasters_targeting_industry(
        shared,
        crate::industry_type::IndustryID::from_base(7),
    );
}

/// The service table `disaster_clear_square_clears_house_and_human_rail_as_its_owner` runs
/// under: the real landscape command, whose cost records each clear, the fixture's costs
/// and companies, and the signal buffer.
fn clear_fixture() -> (&'static Services, &'static Shared) {
    let costs = leak(crate::services::CommandCostServices {
        money: crate::test_tables::const_default1,
        ..crate::test_kit::FAKE_COMMAND_COSTS
    });
    // Every company is valid; company 1 is human, every other company an AI.
    let companies = crate::test_kit::TestCompanies::new().leak();
    let mut id = CompanyID::Begin;
    while id < crate::company_type::MAX_COMPANIES {
        companies.add(id, |c| c.is_ai = id != CompanyID::from_base(1));
        id.increment();
    }
    let finance = leak(crate::company::FinanceServices {
        pool: companies.slot(),
        ..crate::test_tables::FINANCE
    });
    let mut shared = crate::services::fixture();
    shared.map = fixture::statics();
    let identity = companies.identity(&crate::test_tables::COMPANY_IDENTITY);
    IDENTITY.set(identity);
    shared.company_identity = company_identity;
    shared.water_services = water_services;
    crate::viewport::testing::observe_marks(mark_dirty);
    shared.vehicle_pool = VEHICLES.with_borrow(crate::test_kit::TestVehicles::slot);
    let mut movement_world = crate::test_tables::SHARED;
    movement_world.map = fixture::statics();
    shared.movement = leak(crate::movement::MovementServices {
        shared: leak(movement_world),
        ..crate::test_tables::MOVEMENT
    });
    let shared: &'static mut Shared = Box::leak(Box::new(shared));
    let landscape_shared = Shared { ..*shared };
    let landscape_shared = leak(landscape_shared);
    let commands: &'static crate::services::CommandServices =
        leak(crate::services::CommandServices {
            finance,
            shared: landscape_shared,
            cost: costs,
            landscape_commands,
            ..crate::test_tables::COMMANDS
        });
    COMMANDS.set(commands);
    LANDSCAPE_TABLE.set(leak(crate::landscape_cmd::LandscapeServices {
        shared: landscape_shared,
        costs: leak(crate::services::CommandCostServices {
            expense_money: landscape_expense_money,
            ..*costs
        }),
        commands,
        tile_procs: leak(crate::landscape_cmd::TileServices {
            owners: leak(crate::tile_owner::Services::TEST_TABLE),
            ..crate::test_tables::LANDSCAPE_TILES
        }),
    }));
    crate::command_post::bind(command_post());
    let vehicles = vehicles();
    STATION_COMMANDS.set(leak(crate::station_cmd::CommandServicesTable {
        vehicle: vehicles,
        ..crate::test_tables::STATION_COMMANDS
    }));
    shared.station_commands = station_commands;
    SHARED_TABLE.set(shared);
    let services = leak(Services {
        identity,
        shared,
        vehicles,
        ..crate::test_tables::DISASTER
    });
    (services, shared)
}

/// `DisasterClearSquare` through the real `Command<CMD_LANDSCAPE_CLEAR>::Do`, its nesting and
/// its company handling. A house is cleared as `OWNER_NONE`, plain rail of a human company
/// as `OWNER_WATER` with the signal buffer updated after the company is restored, and a rail
/// depot or an AI's rail is left alone. A top-level command runs its procedure in a test
/// phase and then an execute phase; only the execute phase's clear-ground procedure clears
/// the square.
#[test]
#[allow(unsafe_code)]
fn disaster_clear_square_clears_house_and_human_rail_as_its_owner() {
    crate::services_assert::isolate_test!(isolate_test_check, record_assertion);
    let house = TileIndex::from_base(100);
    let rail = TileIndex::from_base(200);
    let depot = TileIndex::from_base(300);
    let ai_rail = TileIndex::from_base(400);
    let block = TileIndex::from_base(1000);
    // A 64x64 map of clear tiles, writable through the map fixture for the command's clears.
    let mut map = fixture::TestMap::new(6, 6);
    map.set_tile_type(house, TileType::MP_HOUSE);
    for (tile, owner, m5) in [(rail, 1, 0x01), (depot, 1, 0xC0), (ai_rail, 2, 0x01)] {
        map.set_tile_type(tile, TileType::MP_RAILWAY);
        map.with_world(|w| {
            w.types.set_m1(tile, owner);
        });
        map.set_m5(tile, m5);
    }
    let (services, shared) = clear_fixture();
    // SAFETY: `DisasterClearSquare` and the nested release reach the identity, shared and
    // vehicle tables and the shared table's command, landscape, station and movement links,
    // which the fixture leaks.
    let t = unsafe { Tables::new(services) };

    // An airplane in state 1 whose target, in `dest_tile`, is industry 7.
    let airplane = disaster_vehicle();
    airplane
        .v
        .set_subtype(crate::disaster_vehicle::DisasterSubType::ST_AIRPLANE.to_underlying());
    airplane.v.set_dest_tile(TileIndex::from_base(7));
    crate::raw_field::write_field!(
        airplane.v.0.as_ptr(),
        index,
        crate::vehicle_type::VehicleID::from_base(0)
    );
    VEHICLES.with_borrow_mut(|vehicles| vehicles.put(airplane.v));

    // One block queued for company 5 on clear ground, before the house clear. The house's
    // clear leaves it queued, and the rail's clear updates it.
    crate::signal::Signals::new(shared).add_track_to_signal_buffer(
        block,
        crate::track_type::Track::TRACK_X,
        CompanyID::from_base(5),
    );
    let saved = CompanyID::from_base(3);
    // The track's two ends.
    let block_ends = crate::signal::queued_blocks();
    assert_eq!(block_ends, 2);
    for (tile, company, queued) in [
        (house, Owner::OWNER_NONE, block_ends),
        (rail, Owner::OWNER_WATER, 0),
    ] {
        set_current_company(saved);
        airplane.set_state(1);
        CLEARING.set(tile);
        COMMAND_COST.set(ptr::null_mut());
        super::disaster_clear_square(&t, tile);
        // The house's clear leaves the block queued, and the rail's updates it after the
        // commands.
        let clear = Event::Clear {
            tile,
            company,
            queued: block_ends,
        };
        let expected = vec![clear, clear, Event::Cleared(tile)];
        assert_eq!(take_events(), expected, "tile {}", tile.base());
        assert_eq!(
            crate::signal::queued_blocks(),
            queued,
            "tile {}",
            tile.base()
        );
        assert_eq!(
            airplane.state(),
            3,
            "the nested release, tile {}",
            tile.base()
        );
        assert_eq!(current_company().base(), saved.base());
    }

    for tile in [depot, ai_rail] {
        super::disaster_clear_square(&t, tile);
        assert_eq!(take_events(), [], "tile {}", tile.base());
    }
    assert_eq!(FAILED_ASSERTIONS.get(), 0);
}

#[cfg(test)]
thread_local! {
    static COMMANDS: Cell<&'static crate::services::CommandServices> =
        const { Cell::new(&crate::test_tables::COMMANDS) };
    static LANDSCAPE_TABLE: Cell<*const crate::landscape_cmd::LandscapeServices> =
        const { Cell::new(ptr::null()) };
    static STATION_COMMANDS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(ptr::null()) };
}
extern "C" fn landscape_commands() -> *const crate::landscape_cmd::LandscapeServices {
    LANDSCAPE_TABLE.get()
}
extern "C" fn commands() -> &'static crate::services::CommandServices {
    COMMANDS.get()
}
extern "C" fn command_post() -> &'static crate::command_post::Services {
    POST.with(|p| *p)
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    STATION_COMMANDS.get()
}
/// The identity table of the fixture's companies.
extern "C" fn company_identity() -> *const crate::company_identity::Services {
    IDENTITY.get()
}

/// The service table of the daily timer over this thread's map, with `disasters` as the
/// setting and `vehicles` as the vehicle pool.
fn daily_services(disasters: bool, vehicles: &crate::test_kit::TestVehicles) -> &'static Services {
    let mut shared = crate::services::fixture();
    shared.map = fixture::statics();
    shared.vehicle_pool = vehicles.slot();
    settings_game().difficulty.disasters.set(disasters);
    leak(Services {
        identity: crate::test_kit::no_companies(),
        shared: leak(shared),
        vehicles: self::vehicles(),
        ..crate::test_tables::DISASTER
    })
}
/// One day of the timer, with the delay at `delay`; returns the delay after it and its draws.
#[expect(unsafe_code, reason = "the child's own counter and tables")]
fn daily(services: &Services, delay: u16) -> (u16, u32) {
    let counter = super::disaster_delay_storage();
    // SAFETY: The isolated child's counter, and tables whose reachable links it leaks.
    unsafe {
        counter.write(delay);
        super::economy_disaster_daily(services);
        (counter.read(), GAME.taken())
    }
}

/// `_economy_disaster_daily`: the counter wraps below zero without a draw; at zero a new delay of
/// 730 to 1,241 days takes one draw. With disasters on, another draw picks one of the year's: a
/// coal mine subsidence draws twice more, for the industry and the direction, and reports the
/// town of the industry it finds, and each of the seven others asks the pool for its vehicles and
/// ends without one when there is room for one fewer.
#[test]
#[expect(
    unsafe_code,
    reason = "stores to the isolated child's industry spec and the test's own pool"
)]
fn daily_timer_counts_down_then_starts_a_disaster_of_the_year() {
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::timer_game_calendar::CalendarYear;
    crate::services_assert::isolate_test!(isolate_test_check, record_assertion);
    let set_year =
        |year| crate::timer_game_common::set_calendar_year(CalendarYear::from_base(year));
    // The subsidence finds only sea, which it leaves as it is.
    install_map(TileType::MP_WATER, Owner::OWNER_WATER.base());
    let on = &settings_game().difficulty.disasters;
    let vehicles = crate::test_kit::TestVehicles::new();
    let services = daily_services(false, &vehicles);
    GAME.set(511, 511);
    assert_eq!(daily(services, 0), (u16::MAX, 0));
    assert_eq!(daily(services, 2), (1, 0));
    assert_eq!(daily(services, 1), (1241, 1));

    on.set(true);
    // Outside 1930..2100 no disaster is eligible: delay resets (1 draw) with no selection draw.
    for year in [1929, 2100, 2130] {
        set_year(year);
        GAME.set(511, 511);
        assert_eq!(daily(services, 1), (1241, 1), "empty year {year}");
    }
    for (year, random, wanted) in [
        (1930, 0, 2),           // Zeppeliner.
        (1955, 0, 2),           // Small UFO.
        (1965, 0x8000_0000, 2), // Airplane.
        (1990, 0, 3),           // Helicopter, with its rotor.
        (2010, 0, 2),           // Big UFO.
        (1940, u32::MAX, 1),    // Small submarine.
        (2000, u32::MAX, 1),    // Big submarine.
    ] {
        set_year(year);
        GAME.set(random, random);
        // SAFETY: The test's own pool; no call runs while either access lasts.
        unsafe {
            (*vehicles.descriptor()).assertions = true;
            (*vehicles.descriptor()).checked = 7;
        }
        vehicles.leave_room(wanted - 1);
        assert_eq!(daily(services, 1).1, 2, "year {year}");
        // The refused request withdraws the credit.
        // SAFETY: As above.
        let checked = unsafe { (*vehicles.descriptor()).checked };
        assert_eq!(checked, 0, "year {year}");
    }

    // Industry 7, of type 0 at tile 0, is town 3's.
    let towns = crate::town::record::fixture::TestTowns::new();
    let town = towns.add_at(3, |_| {});
    let industries = crate::industry::record::fixture::TestIndustries::new();
    industries.add_at(7, |i| {
        i.location.tile = TileIndex::from_base(0);
        i.town = town.cast();
    });
    let spec =
        crate::industrytype::get_industry_spec(crate::industry_type::IndustryType::from_base(0));
    // SAFETY: The isolated child's own specs.
    unsafe {
        (*spec).behaviour = crate::industrytype::IndustryBehaviours::from_element(
            crate::industrytype::IndustryBehaviour::CanSubsidence,
        )
        .base();
    }
    set_year(1955);
    take();
    // The new delay, the third of the three disasters of 1955, the first mine and north-east.
    // These are the choices of the seed's first four draws.
    GAME.seed(57_352);
    assert_eq!(daily(services, 1), (730, 4));
    let news = take();
    let [Effect::News { headline, ref1, .. }] = news.as_slice() else {
        panic!("one news item: {news:?}");
    };
    assert_eq!(
        *headline,
        encoded(
            crate::table::strings::STR_NEWS_DISASTER_COAL_MINE_SUBSIDENCE.base(),
            &[Param::N(3)]
        )
    );
    // `tile + TileDiffXY(1, 1)` on a map 64 wide.
    assert_eq!(
        *ref1,
        crate::news_type::NewsReference::Tile(TileIndex::from_base(65))
    );
    assert_eq!(FAILED_ASSERTIONS.get(), 0);
}

/// `DisasterTick_Helicopter_Rotors` steps the rotor's sprite every second tick, wraps it after
/// the last one, and updates the position before the viewport.
#[test]
#[expect(unsafe_code, reason = "tables whose reachable links the test leaks")]
fn helicopter_rotors_step_their_sprite_every_second_tick() {
    crate::services_assert::isolate_test!(isolate_test_check, record_assertion);
    #[cfg(test)]
    thread_local! {
        static SPRITES: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }
    fn see(entry: Entry, v: VehicleRef) {
        if entry != (Entry::UpdatePlace { dirty: true }) {
            return;
        }
        assert!(!v.hash_tile_current().is_null());
        SPRITES.with_borrow_mut(|sprites| sprites.push(v.first_sprite()));
    }
    install_map(TileType::MP_CLEAR, 0);
    let mut shared = crate::services::fixture();
    shared.map = fixture::statics();
    let services = leak(Services {
        shared: leak(shared),
        vehicles: vehicles(),
        ..crate::test_tables::DISASTER
    });
    bind_with_screen();
    observe_updates(see);
    // SAFETY: The rotor's tick reaches only the shared and vehicle tables.
    let t = unsafe { Tables::new(services) };
    let v = disaster_vehicle();
    v.v.set_subtype(crate::disaster_vehicle::DisasterSubType::ST_HELICOPTER_ROTORS.to_underlying());
    v.v.set_first_sprite(3903);
    v.v.set_tick_counter(1);
    for _ in 0..4 {
        assert!(super::tick(&t, v));
    }
    assert_eq!(v.v.tick_counter(), 5);
    assert_eq!(SPRITES.take(), [3904, 3902]);
    assert_eq!(GAME.taken(), 0);
    assert_eq!(FAILED_ASSERTIONS.get(), 0);
}

/// Services with pool room and an allocating `new_vehicle` callback, for natural spawn tests.
fn spawn_services(
    vehicles: &crate::test_kit::TestVehicles,
    stations: &crate::test_kit::TestStations,
    new_vehicle: extern "C" fn(VehicleType) -> VehicleRef,
) -> &'static Services {
    let mut shared = crate::services::fixture();
    shared.map = fixture::statics();
    shared.vehicle_pool = vehicles.slot();
    shared.station_pool = stations.slot();
    let mut movement_world = crate::test_tables::SHARED;
    movement_world.map = fixture::statics();
    shared.movement = leak(crate::movement::MovementServices {
        shared: leak(movement_world),
        ..crate::test_tables::MOVEMENT
    });
    let shared: &'static Shared = leak(shared);
    let vehicles_table: &'static crate::vehicle::VehicleServices =
        leak(crate::vehicle::VehicleServices {
            new_vehicle,
            ..*self::vehicles()
        });
    let aircraft = leak(crate::aircraft::Leaves {
        shared,
        vehicle: vehicles_table,
        ..crate::test_tables::AIRCRAFT_LEAVES
    });
    leak(Services {
        aircraft,
        identity: crate::test_kit::no_companies(),
        shared,
        vehicles: vehicles_table,
        ..crate::test_tables::DISASTER
    })
}

/// Natural scheduler spawns with pool capacity: year 2000 creates `ST_BIG_SUBMARINE` (subtype 14),
/// and year 1930's `Disaster_Zeppeliner_Init` targets both small (`AT_SMALL`) and large
/// (`AT_LARGE`) airports while skipping other airport types.
#[test]
#[expect(
    unsafe_code,
    reason = "allocates test disaster records and edits the test station's airport"
)]
fn daily_timer_spawns_big_submarine_and_targets_small_airport_for_zeppeliner() {
    use crate::airport::AirportTypes;
    use crate::disaster_vehicle::DisasterSubType;
    use crate::station_type::StationID;
    use crate::timer_game_calendar::CalendarYear;
    crate::services_assert::isolate_test!(isolate_test_check, record_assertion);
    #[cfg(test)]
    thread_local! {
        static SPAWNED: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn alloc_disaster(kind: VehicleType) -> VehicleRef {
        assert_eq!(kind, VehicleType::VEH_DISASTER);
        let record =
            crate::vehicle_base::VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_DISASTER);
        let v = VehicleRef::of(record);
        SPAWNED.with_borrow_mut(|list| list.push(v));
        v
    }
    install_map(TileType::MP_WATER, Owner::OWNER_WATER.base());
    bind_with_screen();
    let vehicles = crate::test_kit::TestVehicles::new();
    vehicles.leave_room(4);
    let mut stations = crate::test_kit::TestStations::new();
    let airport_tile = TileIndex::from_base(12 * 64 + 10); // (10, 12)
    let station = stations.add(StationID::from_base(0), |st| {
        // SAFETY: The test's own station record.
        unsafe {
            (*st).members.airport.tile = TileIndex::INVALID_TILE;
        }
    });
    let services = spawn_services(&vehicles, &stations, alloc_disaster);
    settings_game().difficulty.disasters.set(true);

    // Year 2000: eligible list is [big-ufo, big-sub]; u32::MAX selects big-sub (index 1).
    crate::timer_game_common::set_calendar_year(CalendarYear::from_base(2000));
    SPAWNED.with_borrow_mut(Vec::clear);
    GAME.set(u32::MAX, u32::MAX);
    assert_eq!(daily(services, 1).1, 3);
    let spawned = SPAWNED.with_borrow(Clone::clone);
    assert_eq!(spawned.len(), 1);
    assert_eq!(
        spawned[0].subtype(),
        DisasterSubType::ST_BIG_SUBMARINE.to_underlying()
    );
    assert_eq!(spawned[0].subtype(), 14);
    assert_eq!(spawned[0].z_pos(), 0);
    assert_eq!(spawned[0].direction(), Direction::DIR_NW);

    // Year 1930: only zeppeliner is eligible. AT_SMALL and AT_LARGE target (tile_x + 2) * 16;
    // other airport types (AT_OILRIG) are ignored and match the no-airport random fallback.
    crate::timer_game_common::set_calendar_year(CalendarYear::from_base(1930));
    let expected_airport_x = (10 + 2) * 16;
    SPAWNED.with_borrow_mut(Vec::clear);
    GAME.set(0, 0);
    assert_eq!(daily(services, 1).1, 3, "no airport");
    let random_x = SPAWNED.with_borrow(|list| list[0].x_pos());
    assert_ne!(random_x, expected_airport_x);
    // SAFETY: The test's own station record; no borrow spans `daily`.
    unsafe {
        (*station).members.airport.tile = airport_tile;
    }
    for (kind, expected_x) in [
        (AirportTypes::AT_SMALL, expected_airport_x),
        (AirportTypes::AT_LARGE, expected_airport_x),
        (AirportTypes::AT_OILRIG, random_x),
    ] {
        // SAFETY: The test's own station record; no borrow spans `daily`.
        unsafe {
            (*station).members.airport.r#type = kind.to_underlying();
        }
        SPAWNED.with_borrow_mut(Vec::clear);
        GAME.set(0, 0);
        assert_eq!(daily(services, 1).1, 3, "airport {kind:?}");
        let spawned = SPAWNED.with_borrow(Clone::clone);
        assert_eq!(spawned.len(), 2, "airport {kind:?}");
        assert_eq!(
            spawned[0].subtype(),
            DisasterSubType::ST_ZEPPELINER.to_underlying()
        );
        assert_eq!(
            spawned[1].subtype(),
            DisasterSubType::ST_ZEPPELINER_SHADOW.to_underlying()
        );
        assert_eq!(spawned[0].x_pos(), expected_x, "airport {kind:?}");
        assert_eq!(spawned[1].x_pos(), expected_x, "airport {kind:?}");
        assert_eq!(
            DisasterVehicle::of(spawned[0]).next().map(|u| u.v),
            Some(spawned[1])
        );
    }
    assert_eq!(FAILED_ASSERTIONS.get(), 0);
}
