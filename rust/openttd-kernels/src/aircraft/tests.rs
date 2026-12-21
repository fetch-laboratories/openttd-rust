/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the aircraft bodies the scenarios cannot distinguish: the rotation table,
//! its unreachable rotation and the native assertions this port added.

use super::{AircraftState, Leaves, Vehicle, World};
use crate::airport::{AirportMovementStates, AirportMovingData, AirportMovingDataFlags};
use crate::direction_type::Direction;
use crate::services::Services;
use std::ffi::c_void;

/// The failed native assertions since the last call, each as the `false` it failed on.
fn take_checks() -> Vec<bool> {
    vec![false; crate::services_assert::take_failure_count()]
}

/// A shared table whose native assertion records, over this thread's empty map.
fn shared() -> &'static Services {
    crate::map_func::fixture::set(
        crate::map_func::TileTypeAllocation {
            base: std::ptr::null(),
            extended: std::ptr::null(),
            count: 0,
            assertions: true,
        },
        6,
    );
    let mut shared = crate::test_tables::SHARED;
    shared.map = crate::map_func::fixture::statics();
    shared.movement = Box::leak(Box::new(crate::movement::MovementServices {
        ..crate::test_tables::MOVEMENT
    }));
    Box::leak(Box::new(shared))
}

/// The unreachable leaf table over `shared` and `vehicle`.
fn leaves(vehicle: crate::vehicle::VehicleServices) -> Leaves {
    let mut leaves = crate::test_tables::AIRCRAFT_LEAVES;
    leaves.shared = shared();
    leaves.vehicle = Box::leak(Box::new(vehicle));
    leaves
}

/// A live aircraft record and state with the original constructor defaults,
/// with a current order of `order_type`.
#[expect(unsafe_code, reason = "binds the test vehicle's fresh order block")]
fn aircraft_with_order(order_type: crate::order_type::OrderType) -> Vehicle {
    let handle = crate::vehicle_base::VehicleRecord::new(
        std::ptr::null_mut(),
        crate::vehicle_type::VehicleType::VEH_AIRCRAFT,
    );
    let orders = Box::leak(Box::new(crate::orders::VehicleOrders {
        current_order: std::mem::MaybeUninit::new(crate::orders::Order {
            r#type: order_type.to_underlying(),
            flags: 0,
            dest: 0,
            refit_cargo: crate::cargo_type::CargoType::CARGO_NO_REFIT.base(),
            wait_time: 0,
            travel_time: 0,
            max_speed: u16::MAX,
        }),
        orders: std::ptr::null_mut(),
        next_shared: std::ptr::null_mut(),
        previous_shared: std::ptr::null_mut(),
    }));
    // SAFETY: The record is live and owned by the test.
    unsafe { (*handle).orders = orders };
    Vehicle {
        handle: handle.cast(),
        state: super::openttd_rust_aircraft_state_new(),
        id: 17,
    }
}

/// A live aircraft record and state with the original constructor defaults,
/// including a default (`OT_NOTHING`) current order.
fn aircraft() -> Vehicle {
    aircraft_with_order(crate::order_type::OrderType::OT_NOTHING)
}

/// One asymmetric input, rotated by each `Direction` the original handles. The
/// expectations are `RotateAirportMovingData`'s formulas on a 2x3-tile airport.
#[test]
fn rotate_airport_moving_data_follows_the_original_rotations() {
    let orig = AirportMovingData {
        x: 3,
        y: 5,
        flags: AirportMovingDataFlags::from_base(0x0123),
        direction: Direction::DIR_NE,
    };
    let cases = [
        (Direction::DIR_N, 3, 5, Direction::DIR_NE),
        (Direction::DIR_E, 5, 48 - 3 - 1, Direction::DIR_SE),
        (Direction::DIR_S, 32 - 3 - 1, 48 - 5 - 1, Direction::DIR_SW),
        (Direction::DIR_W, 32 - 5 - 1, 3, Direction::DIR_NW),
    ];
    for (rotation, x, y, direction) in cases {
        let amd = crate::airport::rotate_airport_moving_data(orig, rotation, 2, 3);
        assert_eq!(
            amd,
            AirportMovingData {
                x,
                y,
                flags: orig.flags,
                direction
            },
            "rotation {rotation:?}"
        );
    }
}

/// `default: NOT_REACHED()` for an odd rotation: the native unreachable path aborts the
/// process, so the test runs it in a child and observes the abnormal exit.
#[test]
fn rotate_airport_moving_data_odd_rotation_is_not_reached() {
    const CHILD: &str = "OPENTTD_AIRCRAFT_ROTATION_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let orig = AirportMovingData {
            x: 0,
            y: 0,
            flags: AirportMovingDataFlags::from_base(0),
            direction: Direction::DIR_N,
        };
        let _ = crate::airport::rotate_airport_moving_data(orig, Direction::DIR_NE, 1, 1);
        // Reaching this line would mean the unreachable path returned.
        std::process::exit(0);
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "aircraft::tests::rotate_airport_moving_data_odd_rotation_is_not_reached",
        ])
        .env(CHILD, "1")
        .status()
        .unwrap();
    assert!(
        !status.success(),
        "the odd rotation must take the native unreachable path"
    );
}

/// `AircraftGetEntryPoint`'s `assert(apc != nullptr)`, before the target station is read.
#[test]
fn aircraft_get_entry_point_asserts_a_null_airport() {
    extern "C" fn no_station(_: u16) -> *const crate::station::Station {
        std::ptr::null()
    }
    extern "C" fn entry(apc: *const c_void, dir: u8) -> u8 {
        assert!(apc.is_null());
        dir
    }
    if crate::services_assert::isolate_test_record(
        "aircraft::tests::aircraft_get_entry_point_asserts_a_null_airport",
    ) {
        return;
    }
    let mut leaves = leaves(crate::test_tables::VEHICLE);
    leaves.station = no_station;
    leaves.airport_entry = entry;
    let v = aircraft();
    take_checks();
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    // With target tile 0 and the aircraft at (0, 0), the direction is DIAGDIR_SE.
    let entry_point = w.aircraft_get_entry_point(v, std::ptr::null(), Direction::DIR_N);
    assert_eq!(entry_point, 1);
    assert_eq!(take_checks(), [false], "assert(apc != nullptr)");
}

/// `AirportMove` at a position past `nofelements`: the debug line, then the failed
/// assertion, then the original body over the out-of-range position.
#[test]
fn airport_move_past_the_last_position_reports_and_asserts() {
    extern "C" fn one_element(_: *const c_void) -> u8 {
        1
    }
    extern "C" fn node(apc: *const c_void, _: u8) -> *const c_void {
        apc
    }
    extern "C" fn heading(_: *const c_void) -> u8 {
        AirportMovementStates::TERM1.to_underlying()
    }
    if crate::services_assert::isolate_test_record(
        "aircraft::tests::airport_move_past_the_last_position_reports_and_asserts",
    ) {
        return;
    }
    let mut leaves = leaves(crate::test_tables::VEHICLE);
    leaves.airport_elements = one_element;
    leaves.node = node;
    leaves.fta_heading = heading;
    let v = aircraft();
    // SAFETY: The test owns the live state allocation.
    unsafe {
        let state: &mut AircraftState = &mut *v.state;
        state.pos = 5;
        state.previous_pos = 5;
        state.state = AirportMovementStates::TERM1.to_underlying();
    }
    crate::debug::tests::take();
    take_checks();
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    let apc = std::ptr::NonNull::<u8>::dangling()
        .as_ptr()
        .cast_const()
        .cast();
    /* At a terminal with no order, AircraftEventHandler_AtTerminal returns at once. */
    assert!(w.airport_move(v, apc));
    let lines = crate::debug::tests::take();
    assert_eq!(
        lines,
        [(
            "misc".to_owned(),
            0,
            b"[Ap] position 5 is not valid for current airport. Max position is 0".to_vec()
        )]
    );
    assert_eq!(take_checks(), [false], "assert(v->pos < apc->nofelements)");
}

/// `AircraftEventHandler_General`, the table's `TO_ALL` entry: `FatalError` with the
/// original's message, which does not return. The test runs it in a child and reads the
/// message the recording fatal-error service prints.
#[test]
fn aircraft_event_handler_general_is_a_fatal_error() {
    const CHILD: &str = "OPENTTD_AIRCRAFT_SCHEME_CHILD";
    extern "C" fn print_fatal(message: *const u8, size: usize) {
        // SAFETY: The service receives the message's bytes for this call.
        let message = unsafe { std::slice::from_raw_parts(message, size) };
        eprintln!("fatal: {}", String::from_utf8_lossy(message));
    }
    if std::env::var_os(CHILD).is_some() {
        let mut leaves = leaves(crate::test_tables::VEHICLE);
        let mut shared = *shared();
        shared.fatal_error = print_fatal;
        leaves.shared = Box::leak(Box::new(shared));
        let v = aircraft();
        // SAFETY: The test owns the live state allocation; state 0 is TO_ALL.
        unsafe { (*v.state).state = 0 };
        // SAFETY: The leaked tables outlive the test.
        let w = unsafe { World::<false>::new(&raw const leaves) };
        w.aircraft_state_handler(v, std::ptr::null());
        std::process::exit(0);
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "aircraft::tests::aircraft_event_handler_general_is_a_fatal_error",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(!output.status.success(), "FatalError does not return");
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("fatal: OK, you shouldn't be here, check your Airport Scheme!\n")
    );
}

/// `AircraftHandleDestTooFar`: on the first report the AI event, and for the local company
/// only the advice news; when the destination is in range again the advice is deleted. The
/// expectations are the original's events, `STR_NEWS_AIRCRAFT_DEST_TOO_FAR` with the vehicle
/// as parameter and `AdviceType::AircraftDestinationTooFar`.
#[test]
#[expect(unsafe_code, reason = "pops the owners' AI queues")]
fn aircraft_handle_dest_too_far_raises_the_original_event_and_advice() {
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle, NewsType};
    use crate::script_event_types::ScriptEvent;
    use crate::table::strings::STR_NEWS_AIRCRAFT_DEST_TOO_FAR;
    use crate::vehicle_type::VehicleID;
    extern "C" fn local() -> u8 {
        3
    }
    let mut leaves = leaves(crate::test_tables::VEHICLE);
    let mut shared = *shared();
    shared.local_company = local;
    leaves.shared = Box::leak(Box::new(shared));
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    // Both owners run an AI: the event reaches only the aircraft's owner's queue.
    let _fixture = crate::ai::tests::Fixture::new();
    let queues = [
        crate::ai::tests::company(3, true),
        crate::ai::tests::company(4, true),
    ];
    // SAFETY: The fixture's hosts are live until it drops.
    let pop = |host| unsafe { crate::script_host::openttd_rust_script_event_pop(host) };
    take();
    crate::window_func::testing::take();
    for owner in [3, 4] {
        let v = aircraft();
        v.base()
            .set_owner(crate::company_type::CompanyID::from_base(owner));
        w.aircraft_handle_dest_too_far(v, true);
        // Already reported: nothing more.
        w.aircraft_handle_dest_too_far(v, true);
        w.aircraft_handle_dest_too_far(v, false);
        w.aircraft_handle_dest_too_far(v, false);
        let mut expected = vec![Effect::ScriptEventNew(ScriptEvent::aircraft_dest_too_far(
            VehicleID::from_base(17),
        ))];
        if owner == 3 {
            expected.push(Effect::News {
                headline: encoded(STR_NEWS_AIRCRAFT_DEST_TOO_FAR.base(), &[Param::N(17)]),
                r#type: NewsType::Advice,
                style: NewsStyle::Small,
                flags: NewsFlags::new(&[NewsFlag::InColour, NewsFlag::VehicleParam0]),
                ref1: NewsReference::Vehicle(VehicleID::from_base(17)),
                ref2: NewsReference::None,
                data: None,
                advice_type: AdviceType::AircraftDestinationTooFar,
            });
        }
        expected.push(Effect::DeleteVehicleNews(
            17,
            AdviceType::AircraftDestinationTooFar.to_underlying(),
        ));
        assert_eq!(take(), expected, "owner {owner}");
        let (own, other) = if owner == 3 {
            (queues[0], queues[1])
        } else {
            (queues[1], queues[0])
        };
        assert!(!pop(own).is_null(), "the owner's AI gets the event");
        assert!(pop(own).is_null(), "once");
        assert!(pop(other).is_null(), "owner {owner}: no other AI gets it");
        // Each report and each clearance marks the start/stop button of the vehicle's view.
        let start_stop = crate::window_func::testing::Effect::SetWindowWidgetDirty(
            crate::window_type::WindowClass::WC_VEHICLE_VIEW,
            crate::window_type::WindowNumber::from_base(17),
            crate::widgets::vehicle_widget::VehicleViewWidgets::WID_VV_START_STOP.to_underlying(),
        );
        assert_eq!(
            crate::window_func::testing::take(),
            [start_stop, start_stop],
            "owner {owner}"
        );
    }
}

/// `Aircraft::Tick` (`aircraft_cmd.cpp`): a normal aircraft opens `PFE_GL_AIRCRAFT` around
/// its tick, here a stopped one whose event handlers return at once; a shadow returns first,
/// opening none and leaving its tick counter.
#[test]
fn tick_times_a_normal_aircraft_only() {
    use crate::framerate_type::{
        PerformanceElement,
        testing::{Effect, sampling, take},
    };
    use crate::vehicle_base::{VehState, VehStates};
    #[cfg(test)]
    thread_local! {
        static AIRCRAFT: std::cell::Cell<Option<crate::vehicle::VehicleRef>> =
            const { std::cell::Cell::new(None) };
    }
    fn current_order_time() -> i64 {
        i64::from(AIRCRAFT.get().unwrap().current_order_time())
    }
    let leaves = leaves(crate::test_tables::VEHICLE);
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    let v = aircraft();
    // SAFETY: The test's fresh record; the consist lives for the test.
    unsafe { (*v.base().0.as_ptr()).consist = crate::orders::openttd_rust_consist_new() };
    v.base()
        .set_subtype(super::AircraftSubType::AIR_AIRCRAFT.to_underlying());
    v.base()
        .set_vehstatus(VehStates::from_element(VehState::Stopped));
    AIRCRAFT.set(Some(v.base()));
    let samples = sampling(current_order_time, || assert!(w.tick(v)));
    assert_eq!(
        take(),
        [
            Effect::AccumulatorBegin(PerformanceElement::PFE_GL_AIRCRAFT),
            Effect::AccumulatorEnd(PerformanceElement::PFE_GL_AIRCRAFT),
        ]
    );
    assert_eq!(
        samples,
        [0, 1],
        "the order time count lies inside the scope"
    );
    assert_eq!(v.base().tick_counter(), 1);
    let shadow = aircraft();
    shadow
        .base()
        .set_subtype(crate::aircraft::AircraftSubType::AIR_SHADOW.to_underlying());
    assert!(w.tick(shadow));
    assert_eq!(take(), []);
    assert_eq!(shadow.base().tick_counter(), 0);
}

mod helipad_service {
    use crate::airport::AirportMovementStates;
    use crate::engine::Lifecycle;
    use crate::vehicle::{EngineRef, VehicleRef};
    use std::cell::Cell;
    use std::ffi::c_void;

    pub(super) type Log = (Option<i32>, Option<i32>, Option<u8>, Option<u16>);
    #[cfg(test)]
    thread_local! {
        pub(super) static ENGINE: Cell<*const Lifecycle> = const { Cell::new(std::ptr::null()) };
        pub(super) static LOG: Cell<Log> = const { Cell::new((None, None, None, None)) };
    }
    pub(super) extern "C" fn node(apc: *const c_void, _: u8) -> *const c_void {
        apc
    }
    pub(super) extern "C" fn heading(_: *const c_void) -> u8 {
        AirportMovementStates::HELIPAD1.to_underlying()
    }
    pub(super) extern "C" fn one_helipad(_: *const c_void) -> u8 {
        1
    }
    pub(super) extern "C" fn engine(_: VehicleRef) -> EngineRef {
        EngineRef::of(ENGINE.get())
    }
    pub(super) extern "C" fn write_economy(_: VehicleRef, date: i32) {
        let (_, c, b, r) = LOG.get();
        LOG.set((Some(date), c, b, r));
    }
    pub(super) extern "C" fn write_calendar(_: VehicleRef, date: i32) {
        let (e, _, b, r) = LOG.get();
        LOG.set((e, Some(date), b, r));
    }
    pub(super) extern "C" fn write_breakdowns(_: VehicleRef, count: u8) {
        let (e, c, _, r) = LOG.get();
        LOG.set((e, c, Some(count), r));
    }
    pub(super) extern "C" fn write_reliability(_: VehicleRef, rel: u16) {
        let (e, c, b, _) = LOG.get();
        LOG.set((e, c, b, Some(rel)));
    }
}

/// `AircraftEventHandler_AtTerminal` (`aircraft_cmd.cpp`): arriving at an airport with helipads
/// services a helicopter only when `order.serviceathelipad` is enabled; with it disabled, all
/// four service writes and the vehicle-details dirty call are skipped.
#[test]
#[expect(
    unsafe_code,
    reason = "binds the test World over stack-owned service tables"
)]
fn helicopter_at_terminal_honors_service_at_helipad() {
    use crate::engine::Lifecycle;
    use crate::order_type::OrderType;
    use crate::settings_type::SettingAddresses;
    use crate::window_func::testing::{Effect, take};
    use crate::window_type::{WindowClass, WindowNumber};
    use helipad_service::{
        ENGINE, LOG, engine, heading, node, one_helipad, write_breakdowns, write_calendar,
        write_economy, write_reliability,
    };

    let mut engine_record = Lifecycle::default();
    engine_record.reliability = 0x1234;
    let _engine_guard = crate::test_kit::ScopedTls::set(&ENGINE, &raw const engine_record);
    let service_at_helipad = std::cell::Cell::new(false);
    let settings = SettingAddresses {
        service_at_helipad: service_at_helipad.as_ptr().cast_const(),
        ..SettingAddresses::NULL
    };
    let mut shared = *shared();
    shared.settings = &raw const settings;
    let mut vehicle_services = crate::test_tables::VEHICLE;
    vehicle_services.engine = engine;
    vehicle_services.write_economy_service = write_economy;
    vehicle_services.write_calendar_service = write_calendar;
    vehicle_services.write_breakdowns = write_breakdowns;
    vehicle_services.write_reliability = write_reliability;
    let mut leaves = leaves(vehicle_services);
    leaves.shared = &raw const shared;
    leaves.node = node;
    leaves.fta_heading = heading;
    leaves.helipads = one_helipad;

    let v = aircraft_with_order(OrderType::OT_GOTO_DEPOT);
    v.base()
        .set_subtype(super::AircraftSubType::AIR_HELICOPTER.to_underlying());
    v.set_previous_pos(1);
    v.set_pos(2);

    // SAFETY: `leaves`, `shared`, and `settings` stay live for the duration of `w`.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    let apc = std::ptr::NonNull::<u8>::dangling().as_ptr().cast();

    // Setting off: arrival enters the terminal but leaves all service fields untouched.
    LOG.set((None, None, None, None));
    take();
    w.aircraft_event_handler_at_terminal(v, apc);
    assert_eq!(LOG.get(), (None, None, None, None));
    assert_eq!(take(), []);

    // Setting on: the same arrival writes all four service fields and dirties vehicle details.
    service_at_helipad.set(true);
    w.aircraft_event_handler_at_terminal(v, apc);
    assert_eq!(
        LOG.get(),
        (
            Some(crate::timer_game_common::economy_date().base()),
            Some(crate::timer_game_common::calendar_date().base()),
            Some(0),
            Some(0x1234),
        )
    );
    assert_eq!(
        take(),
        [Effect::SetWindowDirty(
            WindowClass::WC_VEHICLE_DETAILS,
            WindowNumber::from_base(17),
        )]
    );
}
