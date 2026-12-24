/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
//! Tests of `disaster.rs`. Their unsafe items reach the fixture tables the tests leak, which
//! live for the process, and the costs the command builds in its own storage.
use super::{DisasterVehicle, Services, Tables};
use crate::company_type::{CompanyID, Owner};
use crate::direction_type::{DiagDirection, Direction};
use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, fixture};
use crate::services::{CommandCost, Services as Shared};
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
use std::cell::{Cell, RefCell};
use std::ptr;

#[cfg(test)]
thread_local! {
    static FAILED_ASSERTIONS: Cell<u32> = const { Cell::new(0) };
    static RANDOM: Cell<u32> = const { Cell::new(0) };
    static DRAWS: Cell<u32> = const { Cell::new(0) };
}
extern "C" fn record_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED_ASSERTIONS.set(FAILED_ASSERTIONS.get() + 1);
}
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    RANDOM.get()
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
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    RESOLVER.with(|r| *r)
}

use crate::test_kit::leak;

/// The vehicle table of the disaster vehicles.
fn vehicles() -> &'static crate::vehicle::VehicleServices {
    leak(crate::vehicle::VehicleServices {
        newgrf,
        maintenance: leak(crate::vehicle::maintenance::Services {
            ..crate::test_tables::MAINTENANCE
        }),
        ..crate::test_tables::VEHICLE
    })
}

/// A 64 by 64 map with every tile of `kind`, installed for this thread.
fn install_map(kind: TileType, m1: u8) -> (Vec<BaseTileLayout>, Vec<ExtendedTileLayout>) {
    let base: Vec<_> = (0..4096)
        .map(|_| BaseTileLayout {
            r#type: kind.to_underlying() << 4,
            height: 0,
            m2: 0,
            m1,
            m3: 0,
            m4: 0,
            m5: 0,
        })
        .collect();
    let extended: Vec<_> = (0..4096)
        .map(|_| ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    fixture::set(
        TileTypeAllocation {
            base: base.as_ptr(),
            extended: extended.as_ptr(),
            count: 4096,
            assertions: true,
        },
        6,
    );
    (base, extended)
}

/// The submarine test's service table: the shared table over this thread's map, and the
/// vehicle table with its resolver and maintenance links, all leaked; its other links are
/// null.
fn submarine_services() -> &'static Services {
    let mut shared = crate::services::fixture(ptr::null_mut(), random);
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
    if crate::services_assert::isolate_test_check(
        "disaster::tests::submarine_leaves_row_zero_without_assertion_under_native_debug",
        record_assertion,
    ) {
        return;
    }
    let _map = install_map(TileType::MP_WATER, Owner::OWNER_WATER.base());
    // SAFETY: The small submarine's tick reaches only the shared and vehicle tables and the
    // vehicle table's resolver and maintenance links, which the fixture leaks.
    let t = unsafe { Tables::new(submarine_services()) };
    let v = disaster_vehicle();
    v.v.set_subtype(crate::disaster_vehicle::DisasterSubType::ST_SMALL_SUBMARINE.to_underlying());
    v.v.set_tile(TileIndex::from_base(10)); // (10, 0)
    v.v.set_direction(Direction::DIR_NW);
    v.v.set_tick_counter(0); // Incremented to an odd tick, which moves.
    RANDOM.set(0xFFFF);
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
    assert_eq!(DRAWS.get(), 1);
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
    // The delay is process-wide; the save/load tests hold the same lock.
    let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
    let address = super::openttd_rust_disaster_delay() as usize;
    // SAFETY: The worker runs after this access and is joined before the next.
    unsafe {
        (address as *mut u16).write(41);
    }
    std::thread::spawn(move || {
        let worker = super::openttd_rust_disaster_delay();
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
    /// `_current_company = company`, with the signal buffer's queued block ends at that point.
    SetCompany { company: CompanyID, queued: u32 },
    /// A run of the landscape command's clear, with the current company of that run.
    Clear { tile: TileIndex, company: CompanyID },
    /// `DoClearSquare`'s `MakeClear` of the tile: the executed clear's body, which the
    /// clear-ground procedure reaches only under `DoCommandFlag::Execute`.
    Cleared(TileIndex),
}

#[cfg(test)]
thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static CURRENT: Cell<u8> = const { Cell::new(0) };
    static SHARED_TABLE: Cell<*const Shared> = const { Cell::new(ptr::null()) };
    static AIRPLANE: Cell<Option<DisasterVehicle>> = const { Cell::new(None) };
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
extern "C" fn current_company() -> u8 {
    CURRENT.get()
}
extern "C" fn set_current_company(company: u8) {
    CURRENT.set(company);
    event(Event::SetCompany {
        company: CompanyID::from_base(company),
        queued: queued_signal_blocks(),
    });
}
extern "C" fn water_services() -> *const crate::water::WaterServices {
    static WATER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *WATER.get_or_init(|| {
        extern "C" fn unused1(_: u32) {
            panic!("unexpected clear service");
        }
        extern "C" fn unused2(_: u32, _: u32) {
            panic!("unexpected clear service");
        }
        let clear = leak(crate::ground::ClearServices {
            set_counter: unused2,
            clear_snow: unused1,
            make_clear,
            set_field: unused2,
        });
        ptr::from_ref(leak(crate::water::WaterServices {
            clear,
            ..crate::water::fixture()
        })) as usize
    }) as *const crate::water::WaterServices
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
        company: CompanyID::from_base(CURRENT.get()),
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
/// `MakeClear` of the executed clear's `DoClearSquare`. It records the clear and releases the
/// disasters targeting industry 7, as an industry deletion nested in the executed clear would.
#[expect(unsafe_code, reason = "reads the shared table")]
extern "C" fn make_clear(tile: u32, _: crate::clear_map::ClearGround, _: u32) {
    event(Event::Cleared(TileIndex::from_base(tile)));
    // SAFETY: The test's shared table outlives the command.
    let shared = unsafe { &*SHARED_TABLE.get() };
    super::release_disasters_targeting_industry(
        shared,
        crate::industry_type::IndustryID::from_base(7),
    );
}
/// `MarkTileDirtyByTile`: no viewport.
extern "C" fn nothing1(_: u32) {}
/// The blocks queued in the signal buffer's global set.
#[expect(
    unsafe_code,
    reason = "inspects the signal buffer into a zeroed snapshot"
)]
fn queued_signal_blocks() -> u32 {
    let mut snapshot = Box::new(std::mem::MaybeUninit::<crate::signal::Snapshot>::zeroed());
    // SAFETY: The snapshot is writable, and the test runs alone in its isolated subprocess
    // (`isolate_test_check`), which serializes every access to the signal state.
    unsafe {
        crate::signal::openttd_rust_signal_inspect(snapshot.as_mut_ptr());
        snapshot.assume_init_ref().global_count
    }
}
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    if from == 0 {
        AIRPLANE.get().map(|v| v.v)
    } else {
        None
    }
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
        set_current_company,
        pool: companies.slot(),
        ..crate::test_tables::FINANCE
    });
    let signals = leak(crate::signal::SignalServices { assertions: true });
    let mut shared = crate::services::fixture(ptr::null_mut(), random);
    shared.map = fixture::statics();
    shared.current_company = current_company;
    let identity = companies.identity(&crate::test_tables::COMPANY_IDENTITY);
    IDENTITY.set(identity);
    shared.company_identity = company_identity;
    shared.water_services = water_services;
    shared.mark_dirty = nothing1;
    shared.vehicle_next = vehicle_next;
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
            signals,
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
        ..crate::test_tables::LANDSCAPE
    }));
    shared.command_post = command_post;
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
    if crate::services_assert::isolate_test_check(
        "disaster::tests::disaster_clear_square_clears_house_and_human_rail_as_its_owner",
        record_assertion,
    ) {
        return;
    }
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
            let _ = w.types.set_m1(tile, owner);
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
    AIRPLANE.set(Some(airplane));

    // One block queued for company 5 on clear ground, before the house clear. The house's
    // clear leaves it queued, and the rail's clear updates it.
    crate::signal::context(shared).add_track_to_signal_buffer(
        block,
        crate::track_type::Track::TRACK_X,
        CompanyID::from_base(5),
    );
    let saved = CompanyID::from_base(3);
    // The track's two ends.
    let block_ends = queued_signal_blocks();
    assert_eq!(block_ends, 2);
    for (tile, company, queued) in [
        (house, Owner::OWNER_NONE, block_ends),
        (rail, Owner::OWNER_WATER, 0),
    ] {
        CURRENT.set(saved.base());
        airplane.set_state(1);
        CLEARING.set(tile);
        COMMAND_COST.set(ptr::null_mut());
        super::disaster_clear_square(&t, tile);
        // The company is restored with the block still queued; the house's clear leaves it
        // queued, and the rail's updates it after the restoration.
        let expected = vec![
            Event::SetCompany {
                company,
                queued: block_ends,
            },
            Event::Clear { tile, company },
            Event::Clear { tile, company },
            Event::Cleared(tile),
            Event::SetCompany {
                company: saved,
                queued: block_ends,
            },
        ];
        assert_eq!(take_events(), expected, "tile {}", tile.base());
        assert_eq!(queued_signal_blocks(), queued, "tile {}", tile.base());
        assert_eq!(
            airplane.state(),
            3,
            "the nested release, tile {}",
            tile.base()
        );
        assert_eq!(CURRENT.get(), saved.base());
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

#[cfg(test)]
thread_local! {
    /// The draws still to answer, before [`RANDOM`]'s value repeats.
    static SCRIPT: RefCell<std::collections::VecDeque<u32>> =
        const { RefCell::new(std::collections::VecDeque::new()) };
}
extern "C" fn scripted_random(context: *mut std::ffi::c_void) -> u32 {
    let next = random(context);
    SCRIPT.with_borrow_mut(|script| script.pop_front().unwrap_or(next))
}
/// The service table of the daily timer over this thread's map, with `disasters` as the
/// setting and `can_allocate` as the vehicle pool's answer.
fn daily_services(
    disasters: &'static Cell<bool>,
    can_allocate: extern "C" fn(usize) -> bool,
) -> &'static Services {
    let mut shared = crate::services::fixture(ptr::null_mut(), scripted_random);
    shared.map = fixture::statics();
    shared.settings = leak(crate::settings_type::SettingAddresses {
        disasters: disasters.as_ptr().cast_const(),
        ..crate::settings_type::SettingAddresses::NULL
    });
    leak(Services {
        identity: crate::test_kit::no_companies(),
        shared: leak(shared),
        vehicles: leak(crate::vehicle::VehicleServices {
            can_allocate,
            ..*vehicles()
        }),
        ..crate::test_tables::DISASTER
    })
}
/// One day of the timer, with the delay at `delay`; returns the delay after it and its draws.
#[expect(unsafe_code, reason = "the child's own counter and tables")]
fn daily(services: &Services, delay: u16) -> (u16, u32) {
    DRAWS.set(0);
    let counter = super::disaster_delay_storage();
    // SAFETY: The isolated child's counter, and tables whose reachable links it leaks.
    unsafe {
        counter.write(delay);
        super::economy_disaster_daily(services);
        (counter.read(), DRAWS.get())
    }
}
#[cfg(test)]
thread_local! {
    /// The number of vehicles the last disaster asked room for.
    static WANTED: Cell<usize> = const { Cell::new(0) };
}
extern "C" fn no_room(count: usize) -> bool {
    WANTED.set(count);
    false
}

/// `_economy_disaster_daily`: the counter wraps below zero without a draw; at zero a new delay of
/// 730 to 1,241 days takes one draw. With disasters on, another draw picks one of the year's: a
/// coal mine subsidence draws twice more, for the industry and the direction, and reports the
/// town of the industry it finds, and each of the seven others asks the pool for its vehicles and
/// ends without one when there is no room.
#[test]
#[expect(unsafe_code, reason = "stores to the isolated child's industry spec")]
fn daily_timer_counts_down_then_starts_a_disaster_of_the_year() {
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::timer_game_calendar::CalendarYear;
    if crate::services_assert::isolate_test_check(
        "disaster::tests::daily_timer_counts_down_then_starts_a_disaster_of_the_year",
        record_assertion,
    ) {
        return;
    }
    let set_year =
        |year| crate::timer_game_common::set_calendar_year(CalendarYear::from_base(year));
    // The subsidence finds only sea, which it leaves as it is.
    let _map = install_map(TileType::MP_WATER, Owner::OWNER_WATER.base());
    let on = leak(Cell::new(false));
    let services = daily_services(on, no_room);
    RANDOM.set(511);
    assert_eq!(daily(services, 0), (u16::MAX, 0));
    assert_eq!(daily(services, 2), (1, 0));
    assert_eq!(daily(services, 1), (1241, 1));

    on.set(true);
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
        RANDOM.set(random);
        WANTED.set(0);
        assert_eq!(daily(services, 1).1, 2, "year {year}");
        assert_eq!(WANTED.get(), wanted, "year {year}");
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
    SCRIPT.set([0, u32::MAX, 0, 0].into());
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
}

/// `DisasterTick_Helicopter_Rotors` steps the rotor's sprite every second tick, wraps it after
/// the last one, and updates the position before the viewport.
#[test]
#[expect(unsafe_code, reason = "tables whose reachable links the test leaks")]
fn helicopter_rotors_step_their_sprite_every_second_tick() {
    if crate::services_assert::isolate_test_check(
        "disaster::tests::helicopter_rotors_step_their_sprite_every_second_tick",
        record_assertion,
    ) {
        return;
    }
    #[cfg(test)]
    thread_local! {
        static SPRITES: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn base_viewport(v: VehicleRef) {
        assert!(!v.hash_tile_current().is_null());
        SPRITES.with_borrow_mut(|sprites| sprites.push(v.first_sprite()));
    }
    let _map = install_map(TileType::MP_CLEAR, 0);
    let mut shared = crate::services::fixture(ptr::null_mut(), random);
    shared.map = fixture::statics();
    let services = leak(Services {
        shared: leak(shared),
        vehicles: leak(crate::vehicle::VehicleServices {
            base_viewport,
            ..*vehicles()
        }),
        ..crate::test_tables::DISASTER
    });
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
    assert_eq!(DRAWS.get(), 0);
}
