/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The conversions of `vehicle_sl.cpp` that no save of the harness reaches, over the parent's
//! fixture vehicle pool. Each expectation is read from the original body.

use super::super::super::test_codec::{TestCodec, test_sprite_groups};
use super::super::tests::{Vehicles, new_vehicle_at, vehicle_next};
use super::*;
use crate::airport::AirportBlock;
use crate::cargo_payment::CARGO_PAYMENT_POOL;
use crate::company_type::CompanyID;
use crate::direction_type::Direction;
use crate::engine::Lifecycle;
use crate::engine::records::{AircraftVehicleInfo, RailVehicleInfo, RoadVehicleInfo, VehicleInfo};
use crate::map_func::fixture::TestMap;
use crate::order_type::DestinationID;
use crate::orders::{Leaves as Orders, Order, OrderList, openttd_rust_order_list_new};
use crate::road_type::RoadTypes;
use crate::services::Services;
use crate::settings_type::SettingAddresses;
use crate::station_service::loading_vehicles_push_back;
use crate::station_type::StationID;
use crate::test_kit::{TestCompanies, TestEngines, TestStations, leak};
use crate::test_tables as tt;
use crate::tile_type::TileType;
use crate::vehicle::lifecycle::tests::tables;
use crate::vehicle::scheduler::SchedulerServices;
use crate::vehicle_base::VehStates;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

/* `GroundVehicleSubtypeFlags` (`ground_vehicle.hpp`), as masks. */
const FRONT: u8 = 1 << 0;
const ARTICULATED: u8 = 1 << 1;
const WAGON: u8 = 1 << 2;
const ENGINE: u8 = 1 << 3;
const FREE_WAGON: u8 = 1 << 4;
const MULTIHEADED: u8 = 1 << 5;

const OWNER: CompanyID = CompanyID::from_base(1);
const TILE: TileIndex = TileIndex::from_base(100);

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// Each recorded native call: its name and vehicle.
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static NEWGRF: Cell<*const crate::newgrf_vehicle::Services> =
        const { Cell::new(std::ptr::null()) };
}
fn log(name: &str, v: VehicleRef) {
    LOG.with_borrow_mut(|log| log.push(format!("{name} {}", v.index().base())));
}
fn drain() -> Vec<String> {
    LOG.with_borrow_mut(std::mem::take)
}
extern "C" fn get_image(v: VehicleRef) {
    log("image", v);
}
extern "C" fn update_delta(v: VehicleRef) {
    log("delta", v);
}
extern "C" fn load_viewport(v: VehicleRef) {
    log("viewport", v);
}
extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
    NEWGRF.get()
}

/// Failed native assertions seen by an isolated child.
static FAILED: AtomicU32 = AtomicU32::new(0);
extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
    FAILED.fetch_add(1, Ordering::Relaxed);
}

/// `new (VehicleID(index)) T()` with `subtype`, in the fixture pool.
fn made(index: u32, kind: VehicleType, subtype: u8) -> VehicleRef {
    let v = VehicleRef::of(new_vehicle_at(kind, VehicleID::from_base(index)));
    v.set_subtype(subtype);
    v
}
/// Trains of the `subtypes` and engines, one chain from `index` on.
fn train(index: u32, parts: &[(u8, u16)]) -> Vec<VehicleRef> {
    let parts: Vec<_> = (index..)
        .zip(parts)
        .map(|(index, &(subtype, engine))| {
            let v = made(index, VehicleType::VEH_TRAIN, subtype);
            v.set_engine_type(EngineID::from_base(engine));
            v
        })
        .collect();
    chain(&parts);
    parts
}
fn chain(parts: &[VehicleRef]) {
    for pair in parts.windows(2) {
        tables::link(pair[0], pair[1]);
    }
}
fn subtypes(parts: &[VehicleRef]) -> Vec<u8> {
    parts.iter().map(|v| v.subtype()).collect()
}
/// The message of a conversion's export.
#[expect(unsafe_code, reason = "reads the returned static message")]
fn text(message: Corrupt) -> Option<&'static str> {
    // SAFETY: Null or one of the static messages.
    (!message.is_null()).then(|| unsafe { CStr::from_ptr(message) }.to_str().unwrap())
}

/// An engine of `kind`.
fn engine(kind: VehicleType, info: VehicleInfo) -> Lifecycle {
    let mut engine = Lifecycle::default();
    engine.r#type = kind;
    engine.vehicle_info_type = kind;
    engine.vehicle_info = info;
    engine
}
fn rail_engine(railveh_type: RailVehicleTypes, image_index: u8) -> Lifecycle {
    let rail = RailVehicleInfo {
        image_index,
        railveh_type: railveh_type.to_underlying(),
        ..RailVehicleInfo::default()
    };
    engine(VehicleType::VEH_TRAIN, VehicleInfo { rail })
}
/// An engine pool of `engines`, from index 0 on.
fn engine_pool(engines: Vec<Lifecycle>) -> *const *const crate::pool::PoolDescriptor {
    let pool = Box::leak(Box::new(TestEngines::new()));
    for (index, engine) in (0..).zip(engines) {
        pool.add(EngineID::from_base(index), engine);
    }
    pool.slot()
}

/// The shared table over the fixture's vehicles and this thread's map.
fn shared_table(base: &Services) -> &'static Services {
    leak(Services {
        map: crate::map_func::fixture::statics(),
        sprite_groups: test_sprite_groups,
        vehicle_next,
        ..*base
    })
}
/// The base vehicle table over the fixture's `vehicles`, `shared`, `engines` and the
/// controllers of `scheduler`. Its presentation slots record.
fn vehicle_table(
    vehicles: &Vehicles,
    shared: &'static Services,
    engines: *const *const crate::pool::PoolDescriptor,
    scheduler: &SchedulerServices,
) -> &'static VehicleServices {
    // Bind the recording tables of the windows and the news.
    crate::window_func::testing::take();
    crate::news_func::testing::take();
    let capabilities =
        leak(crate::engine_capabilities::test_table_with_shared(shared).with_pool(engines));
    NEWGRF.set(leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(capabilities)
            .with_shared(shared),
    ));
    tables::vehicles(&tables::Parts {
        base: VehicleServices {
            engine_pool: engines,
            get_image,
            load_viewport,
            newgrf,
            update_delta,
            ..tt::VEHICLE
        },
        scheduler: SchedulerServices {
            pool: vehicles.scheduler.pool,
            ..*scheduler
        },
        ..tables::Parts::new(shared, log)
    })
}

/// The other part of each vehicle of `parts`, by index.
fn others(parts: &[VehicleRef]) -> Vec<Option<u32>> {
    parts
        .iter()
        .map(|v| v.other_multiheaded_part().map(|other| other.index().base()))
        .collect()
}

/// `ConnectMultiheadedTrains`: a train pairs each front with the next free part of its engine
/// type, which it turns around; a free chain pairs like brackets. A rear part without a front
/// becomes a front, and a front without a rear forgets that it is multiheaded.
#[test]
fn multiheaded_parts_pair_in_sequence_in_trains_and_like_brackets_in_free_chains() {
    let vehicles = Vehicles::new();
    let shared = shared_table(&tt::SHARED);
    let vs = vehicle_table(
        &vehicles,
        shared,
        engine_pool(Vec::new()),
        &SchedulerServices::TEST_TABLE,
    );
    let front = ENGINE | MULTIHEADED;

    let sequence = train(
        0,
        &[
            (FRONT | front, 5),
            (WAGON, 6),
            (front, 5), // An engine where the rear belongs: it is turned around.
            (front, 5),
            (MULTIHEADED, 7), // Another engine type, a rear part without a front.
            (MULTIHEADED, 5),
        ],
    );
    let brackets = train(
        10,
        &[
            (FREE_WAGON | front, 5),
            (front, 5),
            (MULTIHEADED, 5),
            (MULTIHEADED, 5),
            (front, 5), // A front without a rear.
        ],
    );
    for v in sequence.iter().chain(&brackets) {
        v.set_spritenum(40);
    }
    // A stale link of the loaded game is dropped first.
    sequence[1].set_other_multiheaded_part(Some(sequence[0]));

    openttd_rust_connect_multiheaded_trains(vs);

    assert_eq!(
        others(&sequence),
        [Some(2), None, Some(0), Some(5), None, Some(3)]
    );
    assert_eq!(
        subtypes(&sequence),
        [
            FRONT | front,
            WAGON,
            MULTIHEADED,
            front,
            ENGINE,
            MULTIHEADED
        ]
    );
    let sprites =
        |parts: &[VehicleRef]| -> Vec<u8> { parts.iter().map(|v| v.spritenum()).collect() };
    assert_eq!(sprites(&sequence), [40, 40, 41, 40, 39, 40]);

    assert_eq!(
        others(&brackets),
        [Some(13), Some(12), Some(11), Some(10), None]
    );
    assert_eq!(
        subtypes(&brackets),
        [FREE_WAGON | front, front, MULTIHEADED, MULTIHEADED, ENGINE]
    );
    assert_eq!(sprites(&brackets), [40; 5]);
}

/// `ConvertOldMultiheadToNew` converts each old subtype by its engine and ends at the first
/// unknown one: the parts before it are converted, and the trains after it keep the mark of the
/// old format.
#[test]
fn an_invalid_train_subtype_ends_the_conversion_where_it_is() {
    const SINGLE: u16 = 0;
    const CAR: u16 = 1;
    const DUAL: u16 = 2;
    let vehicles = Vehicles::new();
    let shared = shared_table(&tt::SHARED);
    let engines = engine_pool(vec![
        rail_engine(RailVehicleTypes::RAILVEH_SINGLEHEAD, 10),
        rail_engine(RailVehicleTypes::RAILVEH_WAGON, 12),
        rail_engine(RailVehicleTypes::RAILVEH_MULTIHEAD, 20),
    ]);
    let vs = vehicle_table(&vehicles, shared, engines, &SchedulerServices::TEST_TABLE);

    let whole = train(
        0,
        &[
            (0, DUAL),
            (1, DUAL),
            (2, CAR),
            (2, DUAL),
            (2, DUAL),
            (2, SINGLE),
        ],
    );
    whole[3].set_spritenum(21); // The rear end's sprite follows the engine's.
    whole[4].set_spritenum(20);
    let free = train(10, &[(4, CAR), (2, CAR)]);
    let broken = train(20, &[(0, SINGLE), (3, SINGLE), (2, CAR)]);
    let after = train(30, &[(0, SINGLE)]);

    let message = openttd_rust_convert_old_multihead_to_new(vs);

    assert_eq!(text(message), Some("Invalid train subtype"));
    assert_eq!(
        subtypes(&whole),
        [
            FRONT | ENGINE | MULTIHEADED,
            ARTICULATED,
            WAGON,
            MULTIHEADED,
            ENGINE | MULTIHEADED,
            ENGINE
        ]
    );
    assert_eq!(subtypes(&free), [WAGON | FREE_WAGON, WAGON]);
    assert_eq!(subtypes(&broken), [FRONT | ENGINE, 3, 0x82]);
    assert_eq!(subtypes(&after), [0x80]);
}

/// `AfterLoadVehiclesPhase1` before `SLV_157` turns the road vehicle subtype into flags and ends
/// at the first unknown one, before `CheckValidVehicles`: no vehicle's engine type changes.
#[test]
fn an_invalid_road_vehicle_subtype_ends_phase_1() {
    let vehicles = Vehicles::new();
    let _codec = TestCodec::new(SaveLoadVersion(156));
    let shared = shared_table(&tt::SHARED);
    let vs = vehicle_table(
        &vehicles,
        shared,
        engine_pool(Vec::new()),
        &SchedulerServices::TEST_TABLE,
    );
    let road: Vec<_> = (0..)
        .zip([0, 1, 5, 0])
        .map(|(index, subtype)| {
            let v = made(index, VehicleType::VEH_ROAD, subtype);
            v.set_engine_type(EngineID::from_base(77));
            v
        })
        .collect();
    chain(&road[..2]);

    let message = openttd_rust_after_load_vehicles_phase1(vs, 1);

    assert_eq!(text(message), Some("Invalid road vehicle subtype"));
    assert_eq!(subtypes(&road), [FRONT, ARTICULATED, 5, 0]);
    let first = [0, 0, 2, 3].map(|index| Some(road[index]));
    assert_eq!(
        road.iter().map(|v| v.first_link()).collect::<Vec<_>>(),
        first
    );
    assert!(road.iter().all(|v| v.engine_type().base() == 77));
}

/// `AfterLoadVehiclesPhase2` ends at an aircraft without a shadow and at a helicopter without a
/// rotor: every vehicle has its occupancy, only those before it their sprites and positions.
#[test]
fn an_aircraft_without_its_parts_ends_phase_2() {
    for (parts, message) in [
        (1, "Missing shadow for aircraft"),
        (2, "Missing rotor for helicopter"),
    ] {
        let vehicles = Vehicles::new();
        let _map = TestMap::new(6, 6);
        let shared = shared_table(&tt::SHARED);
        let vs = vehicle_table(
            &vehicles,
            shared,
            engine_pool(Vec::new()),
            &SchedulerServices::TEST_TABLE,
        );
        let before = made(0, VehicleType::VEH_EFFECT, 0);
        let helicopter: Vec<_> = (1..=parts)
            .zip([
                AircraftSubType::AIR_HELICOPTER.to_underlying(),
                AircraftSubType::AIR_SHADOW.to_underlying(),
            ])
            .map(|(index, subtype)| made(index, VehicleType::VEH_AIRCRAFT, subtype))
            .collect();
        chain(&helicopter);
        let after = made(5, VehicleType::VEH_EFFECT, 0);
        drain();

        let returned = openttd_rust_after_load_vehicles_phase2(vs, 0);

        assert_eq!(text(returned), Some(message));
        assert_eq!(drain(), ["delta 0", "viewport 0", "image 1"]);
        for v in [before, helicopter[0], after] {
            // `CalcPercentVehicleFilled` of a vehicle without capacity.
            assert_eq!(trip_occupancy(v), 100);
        }
    }
}
#[expect(unsafe_code, reason = "reads the live record's field")]
fn trip_occupancy(v: VehicleRef) -> i8 {
    read_field!(v.0.as_ptr(), trip_occupancy)
}

/// `AfterLoadVehiclesPhase2`: the first small UFO on its way to a road vehicle becomes its
/// target entry, the second is deleted without the rest of the body, and the walk goes on with
/// the next vehicle. A UFO that has no target yet stays.
#[test]
#[expect(unsafe_code, reason = "reads the live road vehicle's owner")]
fn phase_2_deletes_the_second_ufo_of_one_road_vehicle_and_goes_on() {
    extern "C" fn road_info(_: RoadType) -> *const crate::road::RoadTypeInfo {
        std::ptr::null()
    }
    extern "C" fn powered(_: *const crate::road::RoadTypeInfo) -> RoadTypes {
        RoadTypes::from_base(1)
    }
    extern "C" fn type_availability() -> *const crate::type_availability::Services {
        leak(crate::type_availability::Services {
            road_info,
            road_powered_roadtypes: powered,
            ..tt::TYPE_AVAILABILITY
        })
    }
    static MODEL: u8 = 0; // `AM_ORIGINAL`

    let vehicles = Vehicles::new();
    let mut map = TestMap::new(6, 6);
    map.fill_tile_type(TileType::MP_ROAD);
    let shared = shared_table(&Services {
        settings: leak(SettingAddresses {
            roadveh_acceleration_model: &raw const MODEL,
            ..SettingAddresses::NULL
        }),
        type_availability,
        ..tt::SHARED
    });
    let road = RoadVehicleInfo {
        max_speed: 112,
        ..RoadVehicleInfo::default()
    };
    let engines = engine_pool(vec![engine(VehicleType::VEH_ROAD, VehicleInfo { road })]);
    let controller = Box::leak(Box::new(crate::road::Leaves {
        ground: leak(crate::vehicle::GroundServices {
            physics: &tt::GROUND_VEHICLE,
        }),
        shared,
        ..tt::ROAD_LEAVES
    }));
    let vs = vehicle_table(
        &vehicles,
        shared,
        engines,
        &SchedulerServices {
            road: controller,
            ..SchedulerServices::TEST_TABLE
        },
    );
    controller.vehicle = vs;

    let target = made(1, VehicleType::VEH_ROAD, FRONT);
    target.set_engine_type(EngineID::from_base(0));
    target.set_tile(TILE);
    target.set_cur_speed(30);
    let ufo = |index, state| {
        let v = made(
            index,
            VehicleType::VEH_DISASTER,
            DisasterSubType::ST_SMALL_UFO.to_underlying(),
        );
        crate::disaster::DisasterVehicle::of(v).set_state(state);
        v.set_dest_tile(TileIndex::from_base(1));
        v.set_tile(TILE);
        v
    };
    ufo(2, 1);
    ufo(3, 1);
    ufo(4, 0);
    made(5, VehicleType::VEH_EFFECT, 0);
    drain();

    assert_eq!(text(openttd_rust_after_load_vehicles_phase2(vs, 0)), None);

    assert_eq!(
        drain(),
        [
            "image 1",
            "delta 1",
            "viewport 1",
            "delta 2",
            "viewport 2",
            "mark_all_viewports_dirty 3",
            "remove_from_viewport_hash 3",
            "destroy 3",
            "delta 4",
            "viewport 4",
            "delta 5",
            "viewport 5",
        ]
    );
    // SAFETY: The live road vehicle's owner.
    let targeted_by = unsafe { crate::road::disaster_vehicle(target.road()) };
    assert_eq!(targeted_by, VehicleID::from_base(2));
    assert_eq!(read_field!(target.ground(), cache.last_speed), 30);
    assert_eq!(target.cached_max_speed(), 112);
    assert_eq!(target.compatible_roadtypes(), RoadTypes::from_base(1));
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static LISTS: RefCell<Vec<*mut OrderList>> = const { RefCell::new(Vec::new()) };
    static ORDERS: Cell<*const Orders> = const { Cell::new(std::ptr::null()) };
    static COMPANY: Cell<*const crate::company::Services> = const { Cell::new(std::ptr::null()) };
}
extern "C" fn allocate_list() -> *mut OrderList {
    let list = openttd_rust_order_list_new();
    LISTS.with_borrow_mut(|lists| lists.push(list));
    list
}
extern "C" fn can_allocate() -> u8 {
    1
}
extern "C" fn orders_table() -> *const Orders {
    ORDERS.get()
}
extern "C" fn company() -> *const crate::company::Services {
    COMPANY.get()
}
extern "C" fn settings() -> &'static crate::settings_table::Services {
    leak(tt::SETTINGS)
}
extern "C" fn command() -> &'static crate::services::CommandServices {
    leak(crate::services::CommandServices {
        company,
        ..tt::COMMANDS
    })
}
extern "C" fn command_post() -> &'static crate::command_post::Services {
    leak(crate::command_post::Services {
        command,
        ..tt::COMMAND_POST
    })
}

/// The base vehicle table over an order list pool that records its allocations, the command and
/// company tables, and a road engine and a train engine.
fn list_tables(vehicles: &Vehicles) -> &'static VehicleServices {
    COMPANY.set(leak(crate::company::Services {
        settings,
        ..tt::COMPANY
    }));
    let shared = shared_table(&Services {
        command_post,
        company_identity: crate::test_kit::company_identity,
        ..tt::SHARED
    });
    let engines = engine_pool(vec![
        engine(
            VehicleType::VEH_ROAD,
            VehicleInfo {
                road: RoadVehicleInfo::default(),
            },
        ),
        rail_engine(RailVehicleTypes::RAILVEH_SINGLEHEAD, 0),
    ]);
    let base = vehicle_table(vehicles, shared, engines, &SchedulerServices::TEST_TABLE);
    let vs = leak(VehicleServices {
        orders: orders_table,
        ..*base
    });
    ORDERS.set(leak(Orders {
        allocate_list,
        base: vs,
        list_can_allocate_item: can_allocate,
        scheduler: base.scheduler(),
        ..tt::ORDERS
    }));
    vs
}

/// A shared chain without a list, before `SLV_105`: every vehicle gets the one new list, whose
/// first vehicle is the front and whose `num_vehicles` stays 0, because the original sets only
/// `first_shared`. The rest of the phase then gives the service interval flags and replaces the
/// engine types that name no train engine.
#[test]
fn a_shared_chain_without_a_list_gets_one_empty_list() {
    let vehicles = Vehicles::new();
    let _codec = TestCodec::new(SaveLoadVersion(104));
    let companies = TestCompanies::new().leak();
    companies.add(OWNER, |c| {
        c.settings.vehicle.servint_trains = 150;
        c.settings.vehicle.servint_ispercent = true;
    });
    let _identity =
        crate::test_kit::install_company_identity(companies.identity(&tt::COMPANY_IDENTITY));
    let vs = list_tables(&vehicles);

    let trains: Vec<_> = [(1, 150), (0, 150), (9, 99), (1, 150)]
        .into_iter()
        .zip(0..)
        .map(|((engine, interval), index)| {
            let v = train(index, &[(FRONT | ENGINE, engine)])[0];
            v.set_owner(OWNER);
            v.set_service_interval(interval);
            v
        })
        .collect();
    share_next(trains[0], trains[1]);
    share_next(trains[1], trains[2]);

    assert_eq!(text(openttd_rust_after_load_vehicles_phase1(vs, 1)), None);

    let lists = LISTS.take();
    let [list] = lists[..] else {
        panic!("one list, not {}", lists.len());
    };
    let list = orders::OrderListRef::of(list);
    for v in &trains[..3] {
        assert!(orders::order_list(*v) == Some(list));
    }
    assert!(orders::order_list(trains[3]).is_none());
    assert_eq!(list.get_first_shared_vehicle(), Some(trains[0]));
    assert_eq!(list.get_num_vehicles(), 0);
    assert!(!list.is_shared());
    let previous: Vec<_> = trains.iter().map(|v| orders::previous_shared(*v)).collect();
    assert_eq!(previous, [None, Some(trains[0]), Some(trains[1]), None]);

    let custom: Vec<_> = trains
        .iter()
        .map(|v| v.service_interval_is_custom())
        .collect();
    assert_eq!(custom, [false, false, true, false]);
    assert!(trains.iter().all(|v| v.service_interval_is_percent()));
    assert!(
        trains
            .iter()
            .all(|v| v.engine_type() == EngineID::from_base(1))
    );
}
/// `v->next_shared = next`, as the loaded game has it: the previous link is not saved.
#[expect(unsafe_code, reason = "links the test's own records")]
fn share_next(v: VehicleRef, next: VehicleRef) {
    let members = read_field!(v.0.as_ptr(), orders);
    write_field!(members, next_shared, next.0.as_ptr());
}

/// `v->current_order` becomes one of `order_type`.
fn give_order(v: VehicleRef, order_type: OrderType) {
    let order = Order::new(order_type.to_underlying(), 0, DestinationID::from_base(0));
    orders::current_order(v).copy_assign(order);
}

/// The base vehicle table over an aircraft table that records, for a helicopter engine and the
/// stations of `stations`, and the shared table it names.
#[expect(
    unsafe_code,
    reason = "the aircraft table's slots are unsafe functions"
)]
fn aircraft_tables(
    vehicles: &Vehicles,
    stations: &TestStations,
) -> (&'static VehicleServices, &'static Services) {
    extern "C" fn entry(_: *const c_void, direction: u8) -> u8 {
        10 + direction
    }
    unsafe extern "C" fn viewport(a: aircraft::Vehicle) {
        log("full viewport", a.base());
    }
    unsafe extern "C" fn rotor_image(a: aircraft::Vehicle) {
        log("rotor image", a.base());
    }
    extern "C" fn base_viewport(v: VehicleRef) {
        log("part viewport", v);
    }
    static BREAKDOWNS: u8 = 0;
    static DUMMY_AIRPORT: u8 = 0;

    let movement = Box::leak(Box::new(crate::movement::MovementServices {
        ..tt::MOVEMENT
    }));
    let shared = shared_table(&Services {
        movement: &raw const *movement,
        settings: leak(SettingAddresses {
            vehicle_breakdowns: &raw const BREAKDOWNS,
            ..SettingAddresses::NULL
        }),
        station_pool: stations.slot(),
        ..tt::SHARED
    });
    movement.shared = shared;
    let mut airports = crate::newgrf_airport::Services::with_shared(shared);
    airports.dummy_fta = (&raw const DUMMY_AIRPORT).cast();
    crate::newgrf_airport::exchange(leak(airports));
    let info = AircraftVehicleInfo {
        max_speed: 590,
        ..AircraftVehicleInfo::default()
    };
    let engines = engine_pool(vec![engine(
        VehicleType::VEH_AIRCRAFT,
        VehicleInfo { aircraft: info },
    )]);
    let controller = Box::leak(Box::new(aircraft::Leaves {
        airport_entry: entry,
        rotor_image,
        shared,
        viewport,
        ..tt::AIRCRAFT_LEAVES
    }));
    let base = vehicle_table(
        vehicles,
        shared,
        engines,
        &SchedulerServices {
            aircraft: controller,
            ..SchedulerServices::TEST_TABLE
        },
    );
    let vs = leak(VehicleServices {
        base_viewport,
        ..*base
    });
    controller.vehicle = vs;
    (vs, shared)
}

/// The vehicles of the live queue of `station`, front first.
#[expect(unsafe_code, reason = "reads the fixture station's queue")]
fn queued(station: *mut crate::base_station_base::BaseStation) -> Vec<VehicleRef> {
    let mut waiting = Vec::new();
    // SAFETY: The live station's queue, which nothing changes while it is read.
    unsafe {
        let mut iter = loading_vehicles_begin(station);
        while !iter.is_null() {
            waiting.push(VehicleRef::of(loading_vehicles_value(iter)));
            iter = loading_vehicles_next(iter);
        }
    }
    waiting
}

/// `UpdateOldAircraft` (`SLV_2`, minor 2): an aircraft stopped in a terminal goes to the hangar
/// and keeps the rest. A helicopter that was loading starts to fly: it loses its order, its
/// place in the station's queue and its payment, at the flight level over the entry of the dummy
/// airport. Other vehicles stay in the queue, and every airport's blocks are clear.
#[test]
#[expect(unsafe_code, reason = "fills the fixture station's queue")]
fn old_aircraft_leave_the_ground_and_the_loading_queue() {
    if crate::services_assert::isolate_test_check(
        "saveload::vehicle_sl::afterload::tests::old_aircraft_leave_the_ground_and_the_loading_queue",
        record_failure,
    ) {
        return;
    }
    let vehicles = Vehicles::new();
    let _map = TestMap::new(6, 6);
    let stations = Box::leak(Box::new(TestStations::new()));
    let station = stations.add(StationID::from_base(3), |st| {
        Airport::set_blocks(st, AirportBlocks::from_element(AirportBlock::Term1));
    });
    let (vs, shared) = aircraft_tables(&vehicles, stations);

    let stopped = VehStates::from_element(VehState::Stopped);
    let plane: Vec<_> = [
        (0, AircraftSubType::AIR_AIRCRAFT),
        (1, AircraftSubType::AIR_SHADOW),
    ]
    .map(|(index, subtype)| made(index, VehicleType::VEH_AIRCRAFT, subtype.to_underlying()))
    .into();
    chain(&plane);
    plane[0].set_vehstatus(stopped);
    plane[0].set_tile(TILE);

    let helicopter: Vec<_> = [
        (2, AircraftSubType::AIR_HELICOPTER),
        (3, AircraftSubType::AIR_SHADOW),
        (4, AircraftSubType::AIR_ROTOR),
    ]
    .map(|(index, subtype)| made(index, VehicleType::VEH_AIRCRAFT, subtype.to_underlying()))
    .into();
    chain(&helicopter);
    let a = aircraft::Vehicle::of(helicopter[0]);
    a.set_state(AirportMovementStates::TERM1.to_underlying());
    for part in &helicopter {
        part.set_engine_type(EngineID::from_base(0));
    }
    helicopter[0].set_vehstatus(stopped);
    helicopter[0].set_direction(Direction::DIR_NE);
    helicopter[0].set_tile(TILE);
    helicopter[0].set_xy(330, 170);
    give_order(helicopter[0], OrderType::OT_LEAVESTATION);
    assert!(CARGO_PAYMENT_POOL.can_allocate(1));
    let payment = CargoPayment::create(shared, helicopter[0]);
    helicopter[0].set_cargo_payment(payment);

    let queue = [
        train(5, &[(FRONT, 0)])[0],
        helicopter[0],
        train(6, &[(FRONT, 0)])[0],
    ];
    give_order(queue[2], OrderType::OT_LOADING);
    for v in queue {
        // SAFETY: The fixture's live station, whose nodes nothing borrows.
        unsafe { loading_vehicles_push_back(station, v.0.as_ptr()) };
    }
    drain();

    openttd_rust_update_old_aircraft(vs);

    let parked = aircraft::Vehicle::of(plane[0]);
    assert_eq!(
        parked.state(),
        AirportMovementStates::HANGAR.to_underlying()
    );
    assert_eq!((plane[0].vehstatus(), plane[0].tile()), (stopped, TILE));

    let v = helicopter[0];
    assert_eq!(a.state(), AirportMovementStates::FLYING.to_underlying());
    assert!(!v.vehstatus().test(VehState::Stopped));
    assert!(v.current_order().is_type(OrderType::OT_DUMMY));
    assert_eq!((v.cached_max_speed(), v.cur_speed()), (590, 590));
    assert_eq!(helicopter[2].cur_speed(), 32);
    assert_eq!(v.tile(), TileIndex::from_base(0));
    assert_eq!((a.pos(), a.previous_pos()), (a.previous_pos(), a.pos()));
    assert!((10..14).contains(&a.pos()));
    // One pixel to the north-east. Over height 0 the lowest flight level is 120, plus 34 for a
    // helicopter, plus 10 for the direction, less 50 for the speed.
    assert_eq!((v.x_pos(), v.y_pos(), v.z_pos()), (329, 170, 114));
    let steps = [
        "full viewport 2",
        "rotor image 2",
        "part viewport 3",
        "part viewport 4",
    ];
    assert_eq!(drain(), [steps, steps].concat());

    assert!(v.cargo_payment().is_null());
    assert_eq!(CARGO_PAYMENT_POOL.num_items(), 0);
    assert_eq!(queued(station), [queue[0], queue[2]]);
    assert_eq!(Airport::blocks(station), AirportBlocks::from_base(0));
    assert_eq!(FAILED.load(Ordering::Relaxed), 0);
}
