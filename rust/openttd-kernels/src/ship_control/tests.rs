/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests of the ship bodies against expectations read from `ship_cmd.cpp`.

use super::*;
use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation};
use crate::vehicle_base::VehicleRecord;
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};

/// `(type, m1, m4, m5)` of each tile of an 8 by 1 map: canal water, an aqueduct head, a
/// rail bridge head, a half-tile water rail tile, a barren rail tile, the south part of a
/// ship depot along the Y axis and two clear tiles.
fn install_map() -> (Vec<BaseTileLayout>, Vec<ExtendedTileLayout>) {
    let tiles = [
        (
            TileType::MP_WATER,
            WaterClass::Canal.to_underlying() << 5,
            0,
            0,
        ),
        (
            TileType::MP_TUNNELBRIDGE,
            0,
            0,
            TransportType::TRANSPORT_WATER.to_underlying() << 2,
        ),
        (
            TileType::MP_TUNNELBRIDGE,
            0,
            0,
            TransportType::TRANSPORT_RAIL.to_underlying() << 2,
        ),
        (
            TileType::MP_RAILWAY,
            0,
            crate::rail_map::RailGroundType::HalfTileWater.to_underlying(),
            0,
        ),
        (
            TileType::MP_RAILWAY,
            0,
            crate::rail_map::RailGroundType::Barren.to_underlying(),
            0,
        ),
        // `MakeShipDepot`'s `m5`: the depot type in bits 4 to 7, the axis and the part.
        (
            TileType::MP_WATER,
            0,
            0,
            crate::water_map::WaterTileType::Depot.to_underlying() << 4
                | crate::direction_type::Axis::AXIS_Y.to_underlying() << 1
                | crate::water_map::DepotPart::South.to_underlying(),
        ),
        (TileType::MP_CLEAR, 0, 0, 0),
        (TileType::MP_CLEAR, 0, 0, 0),
    ];
    let base: Vec<BaseTileLayout> = tiles
        .iter()
        .map(|&(kind, m1, m4, m5)| BaseTileLayout {
            r#type: kind.to_underlying() << 4,
            height: 0,
            m2: 0,
            m1,
            m3: 0,
            m4,
            m5,
        })
        .collect();
    let extended: Vec<ExtendedTileLayout> = (0..8)
        .map(|_| ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        })
        .collect();
    crate::map_func::fixture::set(
        TileTypeAllocation {
            base: base.as_ptr(),
            extended: extended.as_ptr(),
            count: 8,
            assertions: true,
        },
        3,
    );
    (base, extended)
}
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    unreachable!()
}
/// The shared table of the map [`install_map`] installs.
fn shared() -> Services {
    let movement = Box::leak(Box::new(crate::movement::MovementServices {
        ..crate::test_tables::MOVEMENT
    }));
    Services {
        movement: &raw const *movement,
        ..crate::services::fixture(std::ptr::null_mut(), random)
    }
}
/// A fresh ship record on `tile`.
#[allow(unsafe_code, reason = "stores to the test's fresh record")]
fn ship(tile: TileIndex) -> Ship {
    let record = VehicleRecord::new(std::ptr::null_mut(), VehicleType::VEH_SHIP);
    // SAFETY: The test's fresh record.
    unsafe { (*record).tile = tile };
    Ship::from_vehicle(VehicleRef::of(record))
}
/// Free a ship of [`ship`].
#[allow(unsafe_code, reason = "frees the test's record")]
fn free(v: Ship) {
    // SAFETY: The test's record, freed once.
    unsafe { VehicleRecord::delete(v.v.0.as_ptr()) };
}

#[test]
fn get_effective_water_class_takes_each_arm_and_records_each_assertion() {
    if crate::services_assert::isolate_test_record(
        "ship_control::tests::get_effective_water_class_takes_each_arm_and_records_each_assertion",
    ) {
        return;
    }
    #[cfg(test)]
    let _map = install_map();
    let s = shared();
    let world = World::new(&s);
    let class = |tile| get_effective_water_class(&world, TileIndex::from_base(tile));
    assert!(
        class(0) == WaterClass::Canal && crate::services_assert::failure_count() == 0,
        "the tile's own class"
    );
    assert!(
        class(1) == WaterClass::Canal && crate::services_assert::failure_count() == 0,
        "an aqueduct"
    );
    assert!(
        class(2) == WaterClass::Canal && crate::services_assert::failure_count() == 1,
        "a rail bridge breaks the transport assertion"
    );
    assert!(
        class(3) == WaterClass::Sea && crate::services_assert::failure_count() == 1,
        "half-tile water rail"
    );
    assert!(
        class(4) == WaterClass::Sea && crate::services_assert::failure_count() == 2,
        "barren rail breaks the ground assertion"
    );
}

/// `Ship::GetVehicleTrackdir`'s four arms, which the searches read at entry and no witness
/// distinguishes for a crashed ship or one on an aqueduct.
#[test]
fn get_vehicle_trackdir_takes_each_arm() {
    let _map = install_map();
    let s = shared();
    let world = World::new(&s);
    let v = ship(TileIndex::from_base(5));

    v.set_state(TrackBits::TRACK_BIT_DEPOT);
    v.v.set_direction(Direction::DIR_N);
    v.v.set_vehstatus(VehStates::from_element(VehState::Crashed));
    assert!(
        get_vehicle_trackdir(&world, v) == Trackdir::INVALID_TRACKDIR,
        "a crashed ship has no trackdir, in a depot too"
    );

    v.v.set_vehstatus(VehStates::from_base(0));
    assert!(
        get_vehicle_trackdir(&world, v) == Trackdir::TRACKDIR_Y_SE,
        "in the south part of a Y depot the ship faces out, south-east"
    );

    v.set_state(TrackBits::TRACK_BIT_WORMHOLE);
    v.v.set_direction(Direction::DIR_SW);
    assert!(
        get_vehicle_trackdir(&world, v) == Trackdir::TRACKDIR_X_SW,
        "on an aqueduct the diagonal trackdir of the ship's direction"
    );

    v.set_state(TrackBits::TRACK_BIT_LOWER);
    v.v.set_direction(Direction::DIR_E);
    assert!(
        get_vehicle_trackdir(&world, v) == Trackdir::TRACKDIR_LOWER_E,
        "otherwise the trackdir of its track and direction"
    );
    free(v);
}

/// `ReverseShipIntoTrackdir` from a moving ship with a cached path: the direction and the
/// track of the trackdir, the speed and path cleared and both rotation coordinates narrowed
/// from the position, all before the position update and the one viewport call. The
/// scenarios cannot show it ran: a blocked search that finds no trackdir takes `ReverseShip`.
#[test]
#[allow(
    unsafe_code,
    reason = "reads and fills the test's live owner and removes its record from the tile index"
)]
fn reverse_ship_into_trackdir_turns_onto_the_trackdir_and_stops() {
    const NAME: &str =
        "ship_control::tests::reverse_ship_into_trackdir_turns_onto_the_trackdir_and_stops";
    static FAILED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }
    if crate::services_assert::isolate_test_check(NAME, record_failure) {
        return;
    }
    #[cfg(test)]
    thread_local! {
        static VIEWPORTS: Cell<u32> = const { Cell::new(0) };
        static SHIP: Cell<Option<Ship>> = const { Cell::new(None) };
    }
    extern "C" fn update_viewport(v: VehicleRef, force_update: bool, update_delta: bool) {
        let ship = SHIP.get().unwrap();
        assert!(
            v == ship.v && force_update && update_delta,
            "one forced update"
        );
        // The test's live owner; field-sized reads below via `read_field!`.
        let state = ship.s.as_ptr();
        assert!(
            v.direction() == Direction::DIR_E
                && ship.state() == TrackBits::TRACK_BIT_LOWER
                && v.cur_speed() == 0
                && ship.path_empty()
                // The `int16_t` narrowings of 70,000 and -40,000.
                && read_field!(state, fields.rotation_x_pos) == 4_464
                && read_field!(state, fields.rotation_y_pos) == 25_536,
            "every write precedes the viewport call"
        );
        assert!(
            !read_field!(v.0.as_ptr(), hash_tile_current).is_null(),
            "the position update precedes the viewport call"
        );
        VIEWPORTS.set(VIEWPORTS.get() + 1);
    }
    let _map = install_map();
    let s = shared();
    let leaves = Leaves {
        update_viewport,
        ..crate::test_tables::SHIP_LEAVES
    };
    let v = ship(TileIndex::from_base(6));
    SHIP.set(Some(v));
    v.v.set_direction(Direction::DIR_NE);
    v.v.set_cur_speed(33);
    v.v.set_x_pos(70_000);
    v.v.set_y_pos(-40_000);
    v.set_state(TrackBits::TRACK_BIT_X);
    v.with_path(|path| path.0.push(Trackdir::TRACKDIR_X_NE));

    let t = Tables::new(&leaves, &s);
    reverse_ship_into_trackdir(&t, v, Trackdir::TRACKDIR_LOWER_E);
    assert_eq!(VIEWPORTS.get(), 1, "one viewport call");
    assert_eq!(FAILED.load(Ordering::Relaxed), 0, "no failed assertion");

    crate::vehicle::occupancy::update_vehicle_tile_hash(v.v, std::ptr::null_mut());
    free(v);
}

/// `FindClosestShipDepot`'s two function statics are one process-wide slot, which the
/// game thread and the GUI thread share under the game-state mutex.
#[allow(unsafe_code, reason = "clears the process-wide depot search slot")]
#[test]
fn depot_search_statics_are_reused_across_serialized_game_threads() {
    // Spawn/join provides the same ordering as the native game-state mutex.
    let capacity = std::thread::spawn(|| {
        let mut search = DepotSearch::take();
        search.patches_to_search.reserve(64);
        let capacity = search.patches_to_search.capacity();
        search.put_back();
        capacity
    })
    .join()
    .unwrap();
    let search = DepotSearch::take();
    assert_eq!(search.patches_to_search.capacity(), capacity);
    // SAFETY: This test's slot access; no other test uses it.
    unsafe { *DEPOT_SEARCH.get() = None };
}

/// `Ship::Tick` (`ship_cmd.cpp`) opens `PFE_GL_SHIPS` around the controller: a stopped ship's
/// controller counts its tick inside the scope and returns before its orders.
#[test]
fn tick_times_the_controller() {
    use crate::framerate_type::{
        PerformanceElement,
        testing::{Effect, sampling, take},
    };
    #[cfg(test)]
    thread_local! {
        static SHIP: Cell<Option<VehicleRef>> = const { Cell::new(None) };
    }
    fn tick_counter() -> i64 {
        i64::from(SHIP.get().unwrap().tick_counter())
    }
    let s = shared();
    let leaves = crate::test_tables::SHIP_LEAVES;
    let v = ship(TileIndex::from_base(0));
    v.v.set_vehstatus(VehStates::from_element(VehState::Stopped));
    let t = Tables::new(&leaves, &s);
    SHIP.set(Some(v.v));
    let samples = sampling(tick_counter, || assert!(tick(&t, v)));
    assert_eq!(
        take(),
        [
            Effect::AccumulatorBegin(PerformanceElement::PFE_GL_SHIPS),
            Effect::AccumulatorEnd(PerformanceElement::PFE_GL_SHIPS),
        ]
    );
    assert_eq!(
        samples,
        [0, 1],
        "the controller's tick count lies inside the scope"
    );
    assert_eq!((v.v.tick_counter(), v.v.running_ticks()), (1, 0));
    free(v);
}

/// `ReverseShip` turns the ship about where it is: the speed and the path cleared and both
/// rotation coordinates narrowed from the position, all before the position update and the one
/// viewport call. Saves do not hold the rotation coordinates.
#[test]
#[expect(unsafe_code, reason = "reads the test's live owner")]
fn reverse_ship_turns_about_and_remembers_its_narrowed_position() {
    static FAILED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }
    if crate::services_assert::isolate_test_check(
        "ship_control::tests::reverse_ship_turns_about_and_remembers_its_narrowed_position",
        record_failure,
    ) {
        return;
    }
    thread_local! {
        static VIEWPORTS: Cell<u32> = const { Cell::new(0) };
    }
    extern "C" fn update_viewport(v: VehicleRef, force_update: bool, update_delta: bool) {
        let ship = Ship::of(v);
        assert!(force_update && update_delta);
        assert_eq!((v.direction(), v.cur_speed()), (Direction::DIR_SW, 0));
        assert!(ship.path_empty());
        let state = ship.s.as_ptr();
        assert_eq!(
            (
                read_field!(state, fields.rotation_x_pos),
                read_field!(state, fields.rotation_y_pos)
            ),
            // The `int16_t` narrowings of 32,768 and -32,769.
            (-32_768, 32_767)
        );
        assert!(
            !v.hash_tile_current().is_null(),
            "after the position update"
        );
        VIEWPORTS.set(VIEWPORTS.get() + 1);
    }
    let _map = install_map();
    let s = shared();
    let leaves = Leaves {
        update_viewport,
        ..crate::test_tables::SHIP_LEAVES
    };
    let v = ship(TileIndex::from_base(6));
    v.v.set_direction(Direction::DIR_NE);
    v.v.set_cur_speed(33);
    v.v.set_x_pos(32_768);
    v.v.set_y_pos(-32_769);
    v.with_path(|path| path.0.push(Trackdir::TRACKDIR_X_NE));
    reverse_ship(&Tables::new(&leaves, &s), v);
    assert_eq!(VIEWPORTS.get(), 1);
    assert_eq!(FAILED.load(Ordering::Relaxed), 0);
    crate::vehicle::occupancy::update_vehicle_tile_hash(v.v, std::ptr::null_mut());
    free(v);
}

/// A broken-down ship's tick wraps its counters and counts the breakdown down, and ends before
/// any order or position update: the cached path stays.
#[test]
fn a_broken_down_ship_keeps_its_path() {
    let _map = install_map();
    let s = shared();
    let leaves = crate::test_tables::SHIP_LEAVES;
    let v = ship(TileIndex::from_base(0));
    v.v.set_tick_counter(u8::MAX);
    v.v.set_running_ticks(u8::MAX);
    v.v.set_current_order_time(-1);
    v.v.set_breakdown_ctr(1);
    v.v.set_breakdown_delay(5);
    v.with_path(|path| path.0.push(Trackdir::TRACKDIR_X_NE));
    assert!(tick(&Tables::new(&leaves, &s), v));
    assert_eq!(
        (
            v.v.tick_counter(),
            v.v.running_ticks(),
            v.v.current_order_time()
        ),
        (0, 0, 0)
    );
    assert_eq!(v.v.breakdown_delay(), 4);
    assert!(v.v.hash_tile_current().is_null());
    assert_eq!(
        v.with_path(|path| path.0.clone()),
        [Trackdir::TRACKDIR_X_NE]
    );
    free(v);
}

/// A tile of [`sea`] whose index exceeds 65,535.
const SEA_TILE: TileIndex = TileIndex::from_base(10 + 200 * 512);
/// A sea of 512 by 256 tiles, whose shared table reaches the fixture's water regions and the
/// ship search's curve penalties.
fn sea() -> crate::map_func::fixture::TestMap {
    extern "C" fn water() -> *const crate::water::WaterServices {
        thread_local! {
            static WATER: crate::water::WaterServices = crate::water::fixture();
        }
        WATER.with(std::ptr::from_ref)
    }
    let mut map = crate::map_func::fixture::TestMap::new(9, 8);
    map.fill_tile_type(TileType::MP_WATER);
    // The void border of a map with freeform edges, which holds no neighbours.
    for i in 0..512 {
        for (x, y) in [(i, 0), (i, 255), (0, i / 2), (511, i / 2)] {
            map.set_tile_type(TileIndex::from_base(x + y * 512), TileType::MP_VOID);
        }
    }
    map.with_shared(|s| {
        s.water_services = water;
        s.settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            ship_curve45_penalty: &20,
            ship_curve90_penalty: &100,
            ..crate::settings_type::SettingAddresses::NULL
        }));
        s.movement = Box::leak(Box::new(crate::movement::MovementServices {
            shared: Box::leak(Box::new(*s)),
            ..crate::test_tables::MOVEMENT
        }));
    })
}

/// A ship engine of speed 100.
fn ship_engine() -> crate::engine::Lifecycle {
    let mut engine = crate::engine::Lifecycle::default();
    engine.r#type = VehicleType::VEH_SHIP;
    engine.vehicle_info_type = VehicleType::VEH_SHIP;
    engine.vehicle_info = crate::engine::records::VehicleInfo {
        ship: crate::engine::records::ShipVehicleInfo {
            image_index: 0,
            cost_factor: 0,
            running_cost: 0,
            acceleration: 1,
            max_speed: 100,
            capacity: 0,
            sfx: 0,
            old_refittable: false,
            visual_effect: 0,
            ocean_speed_frac: 0,
            canal_speed_frac: 0,
        },
    };
    engine
}

/// A ship without an order takes the depot order of its list, whose depot lies behind it. The
/// search from the order's destination, not from the stale one ahead, answers "reverse", so the
/// ship turns about and its tick ends there.
#[test]
#[expect(unsafe_code, reason = "sets up the child's depot, engine and orders")]
fn a_new_order_to_a_tile_behind_the_ship_reverses_it() {
    use crate::vehicle::lifecycle::tests::tables;
    thread_local! {
        static ORDERS: Cell<*const crate::orders::Leaves> = const { Cell::new(std::ptr::null()) };
        static INVALIDATED: Cell<u32> = const { Cell::new(0) };
    }
    extern "C" fn orders() -> *const crate::orders::Leaves {
        ORDERS.get()
    }
    /// `VIWD_MODIFY_ORDERS`, with the order taken and the destination still the old one.
    extern "C" fn invalidate_vehicle_order(v: *mut VehicleRecord, data: i32) {
        let v = VehicleRef::of(v);
        assert_eq!((v.dest_tile(), data), (SEA_TILE - 4, -2));
        assert!(v.current_order().is_type(OrderType::OT_GOTO_DEPOT));
        INVALIDATED.set(INVALIDATED.get() + 1);
    }
    if crate::services_assert::isolate_test_record(
        "ship_control::tests::a_new_order_to_a_tile_behind_the_ship_reverses_it",
    ) {
        return;
    }
    let map = sea();
    let shared: &'static Services = Box::leak(Box::new(*map.shared()));
    let vehicles = Box::leak(Box::new(VehicleServices {
        engine_pool: crate::test_kit::TestEngines::one(
            tables::PLAIN_ENGINE,
            Box::leak(Box::new(ship_engine())),
        ),
        orders,
        ..crate::test_tables::VEHICLE
    }));
    ORDERS.set(Box::leak(Box::new(crate::orders::Leaves {
        base: vehicles,
        invalidate_vehicle_order,
        scheduler: Box::leak(Box::new(crate::vehicle::scheduler::SchedulerServices {
            shared,
            vehicle: vehicles,
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        })),
        ..crate::test_tables::ORDERS
    })));
    // The search reads the engine through the movement table's vehicle table.
    let shared: &'static Services = Box::leak(Box::new(Services {
        movement: Box::leak(Box::new(crate::movement::MovementServices {
            shared,
            vehicle: vehicles,
            ..crate::test_tables::MOVEMENT
        })),
        ..*shared
    }));
    let leaves = Leaves {
        update_viewport: crate::test_tables::noop3,
        vehicle: vehicles,
    };
    let depot =
        crate::depot_base::openttd_rust_depot_new(crate::depot_type::DepotID::from_base(0x1234));
    // SAFETY: The child's one live depot.
    unsafe { (*depot).xy = SEA_TILE + 4 };
    let v = ship(SEA_TILE);
    v.v.set_engine_type(tables::PLAIN_ENGINE);
    v.v.set_direction(Direction::DIR_NE);
    v.v.set_cur_speed(33);
    v.v.set_dest_tile(SEA_TILE - 4);
    v.set_state(TrackBits::TRACK_BIT_X);
    v.with_path(|path| path.0.push(Trackdir::TRACKDIR_X_NE));
    let order = crate::orders::Order::new(
        OrderType::OT_GOTO_DEPOT.to_underlying(),
        0,
        DestinationID::from_base(0x1234),
    );
    let list = crate::orders::openttd_rust_order_list_new();
    // SAFETY: The test's live record and list.
    unsafe {
        crate::orders::openttd_rust_order_vector_insert(
            &raw mut (*list).orders,
            0,
            &raw const order,
        );
        (*list).num_manual_orders = 1;
        (*list).num_vehicles = 1;
        (*(*v.v.0.as_ptr()).orders).orders = list;
    }
    // Bind the recording window table.
    crate::window_func::testing::take();
    assert!(tick(&Tables::new(&leaves, shared), v));
    assert_eq!((v.v.dest_tile(), INVALIDATED.get()), (SEA_TILE + 4, 1));
    assert_eq!((v.v.direction(), v.v.cur_speed()), (Direction::DIR_SW, 0));
    assert!(v.path_empty());
    assert_eq!(crate::services_assert::failure_count(), 0);
}

/// `Ship::FindClosestDepot` on a sea of 512 by 256 tiles, whose tile indices exceed 65,535: a depot whose
/// tile is no ship depot is none, nor is another company's, and the ship's own tile is one once
/// it is a ship depot of its owner.
#[test]
#[expect(unsafe_code, reason = "stores to the child's depot")]
fn find_closest_depot_takes_only_a_ship_depot_of_the_owner() {
    if crate::services_assert::isolate_test_record(
        "ship_control::tests::find_closest_depot_takes_only_a_ship_depot_of_the_owner",
    ) {
        return;
    }
    let tile = SEA_TILE;
    let map = sea();
    let leaves = crate::test_tables::SHIP_LEAVES;
    let t = Tables::new(&leaves, map.shared());
    let v = ship(tile);
    v.v.set_owner(crate::company_type::CompanyID::from_base(3));
    let depot =
        crate::depot_base::openttd_rust_depot_new(crate::depot_type::DepotID::from_base(0x1234));
    // SAFETY: The child's one live depot.
    unsafe { (*depot).xy = tile + 4 };
    assert!(!find_closest_depot(&t, v).found);
    // SAFETY: As above.
    unsafe { (*depot).xy = tile };
    for (owner, found) in [(2, false), (3, true)] {
        // `MakeShipDepot`'s south part along the Y axis.
        let world = World::new(map.shared());
        let _ = world.types.set_m1(tile, owner);
        let _ = world.types.set_m5(tile, 3 << 4 | 1 << 1 | 1);
        let closest = find_closest_depot(&t, v);
        assert_eq!(closest.found, found, "owner {owner}");
        if found {
            assert_eq!(
                (
                    closest.location,
                    closest.destination.base(),
                    closest.reverse
                ),
                (tile, 0x1234, false)
            );
        }
    }
    assert_eq!(crate::services_assert::failure_count(), 0);
}
