/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the aircraft bodies the scenarios cannot distinguish: the rotation table,
//! its unreachable rotation and the native assertions this port added.

use super::{AircraftState, Leaves, Vehicle, World};
use crate::airport::{
    AirportBlocks, AirportFTA, AirportFTAClass, AirportFTAClassFlag, AirportFTAClassFlags,
    AirportMovementStates, AirportMovingData, AirportMovingDataFlags,
};
use crate::direction_type::Direction;
use crate::services::Services;
/// The failed native assertions since the last call, each as the `false` it failed on.
fn take_checks() -> Vec<bool> {
    vec![false; crate::services_assert::take_failure_count()]
}

/// A machine of `layout`, with one helipad and still moving data at (0, 0).
const fn machine(layout: &'static [&'static [AirportFTA]]) -> AirportFTAClass {
    const STILL: AirportMovingData = AirportMovingData {
        x: 0,
        y: 0,
        flags: AirportMovingDataFlags::EMPTY,
        direction: Direction::DIR_N,
    };
    AirportFTAClass {
        moving_data: &[STILL; 3],
        layout,
        terminals: &[],
        num_helipads: 1,
        flags: AirportFTAClassFlags::from_element(AirportFTAClassFlag::Helicopters),
        entry_points: [0; 4],
        delta_z: 0,
    }
}

/// The one choice of a position, which leads to position 0.
const fn node(heading: AirportMovementStates) -> AirportFTA {
    AirportFTA {
        blocks: AirportBlocks::EMPTY,
        position: 0,
        next_position: 0,
        heading: heading.to_underlying(),
    }
}

/// The panic message of `f`, which must panic.
fn panic_message(f: impl FnOnce()) -> String {
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).expect_err("a panic");
    panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            panic
                .downcast_ref::<&str>()
                .map(|&message| message.to_owned())
        })
        .expect("a panic message")
}

/// A shared table whose native assertion records, over this thread's empty map.
fn shared() -> &'static Services {
    crate::map_func::fixture::without_tiles(6, 0, true);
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
#[expect(unsafe_code, reason = "writes the test vehicle's fresh record")]
fn aircraft_with_order(order_type: crate::order_type::OrderType) -> Vehicle {
    let handle = crate::vehicle_base::VehicleRecord::new(
        std::ptr::null_mut(),
        crate::vehicle_type::VehicleType::VEH_AIRCRAFT,
    );
    // SAFETY: The record is live and owned by the test.
    unsafe {
        (*(*handle).orders).current_order.r#type = order_type.to_underlying();
        (*handle).index = crate::vehicle_type::VehicleID::from_base(17);
    }
    Vehicle {
        handle: handle.cast(),
        // SAFETY: As above.
        state: unsafe { (*handle).aircraft },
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

/// `default: NOT_REACHED()` for an odd rotation: the native unreachable path.
#[test]
fn rotate_airport_moving_data_odd_rotation_is_not_reached() {
    crate::services_assert::isolate_test!(isolate_test_not_reached, 0);
    let orig = AirportMovingData {
        x: 0,
        y: 0,
        flags: AirportMovingDataFlags::from_base(0),
        direction: Direction::DIR_N,
    };
    let _ = crate::airport::rotate_airport_moving_data(orig, Direction::DIR_NE, 1, 1);
}

/// `AircraftGetEntryPoint`'s `assert(apc != nullptr)`. Past the recorded failure the body
/// reaches the null machine, where a native build would already have stopped.
#[test]
fn aircraft_get_entry_point_asserts_a_null_airport() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let leaves = leaves(crate::test_tables::VEHICLE);
    let v = aircraft();
    take_checks();
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    let message = panic_message(|| {
        w.aircraft_get_entry_point(v, None, Direction::DIR_N);
    });
    assert_eq!(message, "the assertion above");
    assert_eq!(take_checks(), [false], "assert(apc != nullptr)");
}

/// `AirportMove` at a position past `nofelements`: the debug line, then the failed
/// assertion, then the read past the machine's positions.
#[test]
fn airport_move_past_the_last_position_reports_and_asserts() {
    static MACHINE: AirportFTAClass = machine(&[&[node(AirportMovementStates::TERM1)]]);
    crate::services_assert::isolate_test!(isolate_test_record);
    let leaves = leaves(crate::test_tables::VEHICLE);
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
    let message = panic_message(|| {
        w.airport_move(v, &MACHINE);
    });
    assert_eq!(
        message,
        "index out of bounds: the len is 1 but the index is 5"
    );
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
/// message on its standard error.
#[test]
fn aircraft_event_handler_general_is_a_fatal_error() {
    crate::services_assert::isolate_test!(
        isolate_test_aborts,
        "Error: OK, you shouldn't be here, check your Airport Scheme!\n",
    );
    let mut leaves = leaves(crate::test_tables::VEHICLE);
    let shared = *shared();
    leaves.shared = Box::leak(Box::new(shared));
    let v = aircraft();
    // SAFETY: The test owns the live state allocation; state 0 is TO_ALL.
    unsafe { (*v.state).state = 0 };
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    w.aircraft_state_handler(v, &crate::airport::AIRPORTFTA_DUMMY);
    unreachable!("the error ends the process");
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
            crate::widgets::WID_VV_START_STOP,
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
    use crate::settings_type::settings_game;
    use crate::window_func::testing::{Effect, take};
    use crate::window_type::{WindowClass, WindowNumber};

    const AT_HELIPAD: &[AirportFTA] = &[node(AirportMovementStates::HELIPAD1)];
    static MACHINE: AirportFTAClass = machine(&[AT_HELIPAD; 3]);

    let mut engine_record = Lifecycle::default();
    engine_record.reliability = 0x1234;
    let mut engines = crate::test_kit::TestEngines::new();
    engines.add(crate::engine_type::EngineID::from_base(0), engine_record);
    let service_at_helipad = &settings_game().order.serviceathelipad;
    let shared = *shared();
    let mut vehicle_services = crate::test_tables::VEHICLE;
    vehicle_services.engine_pool = engines.slot();
    let mut leaves = leaves(vehicle_services);
    leaves.shared = &raw const shared;

    let v = aircraft_with_order(OrderType::OT_GOTO_DEPOT);
    v.base()
        .set_subtype(super::AircraftSubType::AIR_HELICOPTER.to_underlying());
    v.base()
        .set_engine_type(crate::engine_type::EngineID::from_base(0));
    v.set_previous_pos(1);
    v.set_pos(2);

    // SAFETY: `leaves` and `shared` stay live for the duration of `w`.
    let w = unsafe { World::<false>::new(&raw const leaves) };

    // The four service fields hold values the arrival can be told apart from.
    let b = v.base();
    b.set_date_of_last_service(crate::timer_game_economy::EconomyDate::from_base(-7));
    b.set_date_of_last_service_newgrf(crate::timer_game_calendar::CalendarDate::from_base(-8));
    b.set_breakdowns_since_last_service(9);
    b.set_reliability(10);
    let service = || {
        (
            b.date_of_last_service().base(),
            b.date_of_last_service_newgrf().base(),
            b.breakdowns_since_last_service(),
            b.reliability(),
        )
    };

    // Setting off: arrival enters the terminal but leaves all service fields untouched.
    take();
    w.aircraft_event_handler_at_terminal(v, &MACHINE);
    assert_eq!(service(), (-7, -8, 9, 10));
    assert_eq!(take(), []);

    // Setting on: the same arrival writes all four service fields and dirties vehicle details.
    service_at_helipad.set(true);
    w.aircraft_event_handler_at_terminal(v, &MACHINE);
    assert_eq!(
        service(),
        (
            crate::timer_game_common::economy_date().base(),
            crate::timer_game_common::calendar_date().base(),
            0,
            0x1234,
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

#[cfg(test)]
thread_local! {
    /// The resolver table of the tests whose aircraft have [`fly_tables`]'s engine.
    static RESOLVER: std::cell::Cell<*const crate::newgrf_vehicle::Services> =
        const { std::cell::Cell::new(std::ptr::null()) };
    /// The answer of the speed callback; every other property callback fails.
    static SPEED: std::cell::Cell<u16> =
        const { std::cell::Cell::new(crate::newgrf_callbacks::CALLBACK_FAILED) };
    /// The aircraft, its shadow and its rotor, and the viewport calls they have had.
    static PARTS: std::cell::RefCell<(Vec<crate::vehicle::VehicleRef>, Vec<&'static str>)> =
        const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
}
fn resolver() -> *const crate::newgrf_vehicle::Services {
    RESOLVER.get()
}
#[expect(unsafe_code, reason = "reads the evaluating record")]
extern "C" fn answer_property(
    _: *const crate::newgrf_spritegroup::SpriteGroup,
    ro: *mut crate::newgrf_spritegroup::ResolverObject,
) -> crate::newgrf_spritegroup::ResultValue {
    use crate::newgrf_properties::PropertyID;
    use crate::newgrf_spritegroup::ResolverResult;
    // SAFETY: The evaluator passes its live record.
    let property = unsafe { (*ro).callback_param1 };
    let asks = |p: PropertyID| property == u32::from(p.to_underlying());
    assert!(
        asks(PropertyID::PROP_AIRCRAFT_SPEED)
            || asks(PropertyID::PROP_AIRCRAFT_CARGO_AGE_PERIOD)
            || asks(PropertyID::PROP_AIRCRAFT_RANGE),
        "property {property:#x}"
    );
    let speed = SPEED.get();
    if !asks(PropertyID::PROP_AIRCRAFT_SPEED) || speed == crate::newgrf_callbacks::CALLBACK_FAILED {
        return ResolverResult::Monostate.into();
    }
    ResolverResult::CallbackResult(speed).into()
}
extern "C" fn property_groups() -> *const crate::newgrf_spritegroup::Services {
    static TABLE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *TABLE.get_or_init(|| {
        std::ptr::from_ref(crate::test_kit::leak(
            crate::newgrf_spritegroup::native_table(answer_property),
        )) as usize
    }) as *const crate::newgrf_spritegroup::Services
}
/// The leaf table over `shared` of an aircraft whose engine has speed 37, a cargo age period of
/// 71 and a range of 41, each with a property callback.
fn fly_tables(shared: &'static Services) -> Leaves {
    use crate::engine_type::EngineID;
    use crate::vehicle_type::VehicleType;
    let mut engine = crate::engine::Lifecycle::default();
    engine.r#type = VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info_type = VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info = crate::engine::records::VehicleInfo {
        aircraft: crate::engine::records::AircraftVehicleInfo {
            max_speed: 37,
            max_range: 41,
            ..Default::default()
        },
    };
    engine.info.cargo_age_period = 71;
    let engine: *mut _ = Box::leak(Box::new(engine));
    crate::newgrf_vehicle::give_test_group(engine);
    let pool = crate::test_kit::TestEngines::one(EngineID::from_base(0), engine);
    RESOLVER.set(crate::test_kit::leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(crate::test_kit::leak(
                crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool),
            ))
            .with_sprite_groups(property_groups),
    ));
    let mut leaves = crate::test_tables::AIRCRAFT_LEAVES;
    leaves.shared = shared;
    leaves.vehicle = crate::test_kit::leak(crate::vehicle::VehicleServices {
        engine_pool: pool,
        newgrf: resolver(),
        orders: crate::vehicle::lifecycle::tests::tables::orders,
        ..crate::test_tables::VEHICLE
    });
    leaves
}
/// An aircraft of `parts` parts, of engine 0, which its test leaks.
fn aircraft_of_parts(parts: usize) -> Vehicle {
    let front = aircraft();
    front
        .base()
        .set_engine_type(crate::engine_type::EngineID::from_base(0));
    let mut last = front.base();
    for _ in 1..parts {
        let part = aircraft().base();
        part.set_engine_type(crate::engine_type::EngineID::from_base(0));
        crate::vehicle::lifecycle::tests::tables::link(last, part);
        last = part;
    }
    front
}

/// `UpdateAircraftCache`: a speed callback's answer converts by 128 / 10, and a failed one takes
/// the engine's speed; the aircraft and its shadow each take the engine's cargo age period, and
/// the range, squared as well, the engine's.
#[test]
#[expect(unsafe_code, reason = "builds the test's world over leaked tables")]
fn update_aircraft_cache_takes_the_callback_results_or_the_engine_s_properties() {
    let leaves = fly_tables(shared());
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    let v = aircraft_of_parts(2);
    let shadow = v.base().next().unwrap();
    for (answer, speed) in [(200, 2560), (crate::newgrf_callbacks::CALLBACK_FAILED, 37)] {
        SPEED.set(answer);
        w.update_aircraft_cache(v, true);
        assert_eq!(v.base().cached_max_speed(), speed);
        assert_eq!((v.cached_max_range(), v.cached_max_range_sqr()), (41, 1681));
        assert_eq!(v.base().cached_cargo_age_period(), 71);
        assert_eq!(shadow.cached_cargo_age_period(), 71);
    }
}

/// `GetAircraftFlightLevelBounds` and `GetAircraftFlightLevel` of a disaster vehicle, whose
/// record has no aircraft state: subtype 0 is no helicopter to them, and the correction flag is
/// kept in the disaster's own flags.
#[test]
#[expect(unsafe_code, reason = "passes the test's own flags byte")]
fn a_disaster_flies_at_an_aeroplane_s_level_with_its_own_flags() {
    use crate::vehicle_type::VehicleType;
    let _map = crate::map_func::fixture::TestMap::new(6, 6);
    let mut leaves = crate::test_tables::AIRCRAFT_LEAVES;
    leaves.shared = crate::test_kit::leak(Services {
        map: crate::map_func::fixture::statics(),
        ..crate::test_tables::SHARED
    });
    leaves.vehicle = &crate::test_tables::VEHICLE;
    let v = crate::vehicle::VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
        std::ptr::null_mut(),
        VehicleType::VEH_DISASTER,
    ));
    v.set_direction(Direction::DIR_S);
    v.set_cached_max_speed(1);
    let (mut min, mut max) = (0, 0);
    super::get_aircraft_flight_level_bounds(&leaves, v, Some(&mut min), Some(&mut max));
    assert_eq!((min, max), (30, 270));
    let mut flags = 0;
    for (takeoff, level) in [(false, 1), (true, 2)] {
        // SAFETY: The test's own byte, which nothing else reaches during the call.
        let z = unsafe { super::get_aircraft_flight_level(&leaves, v, &raw mut flags, takeoff) };
        // `VAF_IN_MIN_HEIGHT_CORRECTION` is bit 2.
        assert_eq!((z, flags), (level, 4));
    }
}

/// `SetAircraftPosition` of a helicopter at (1, 0, 1): the aircraft's viewport, for which its file
/// gives a stack of two sprites, its rotor image,
/// then the shadow on the ground with the aircraft's sprites and no palette, then the rotor five
/// pixels above. Each part has its place and sprites before its own viewport call.
#[test]
#[expect(unsafe_code, reason = "stores to and reads the test's own records")]
fn set_aircraft_position_moves_the_aircraft_then_the_shadow_then_the_rotor() {
    use crate::gfx_type::PalSpriteID;
    use crate::vehicle::VehicleRef;
    use crate::vehicle::viewport::testing::{Entry, bind_with_screen, observe_updates};
    /// A stack of the sprites 1001 and 1002, each with a colour map of its own.
    #[expect(unsafe_code, reason = "the evaluating record")]
    extern "C" fn image(
        _: *const crate::newgrf_spritegroup::SpriteGroup,
        ro: *mut crate::newgrf_spritegroup::ResolverObject,
    ) -> crate::newgrf_spritegroup::ResultValue {
        // SAFETY: The evaluator passes its live record.
        let stack = unsafe { (*ro).callback_param1 } >> 8;
        assert!(stack < 2);
        let more = if stack == 0 { i32::MIN } else { 0 };
        crate::newgrf_spritegroup::set_register(0x100, more | 0x47);
        let sprites = crate::newgrf_spritegroup::test_groups::result(1001 + stack, 1);
        crate::newgrf_spritegroup::ResolverResult::ResultSpriteGroup(sprites).into()
    }
    extern "C" fn images() -> *const crate::newgrf_spritegroup::Services {
        crate::test_kit::leak(crate::newgrf_spritegroup::native_table(image))
    }
    /// The parts' own updates. The aircraft's looks for its image, which the shadow copies.
    #[expect(unsafe_code, reason = "loads from the test's live records")]
    fn see(entry: Entry, v: VehicleRef) {
        let forced = Entry::UpdateViewport {
            force_update: true,
            update_delta: false,
        };
        if entry == forced {
            moved("aircraft", 0, (1, 0, 1));
            return;
        }
        if entry != (Entry::UpdatePlace { dirty: true })
            || PARTS.with_borrow(|(parts, _)| parts[0] == v)
        {
            return;
        }
        if PARTS.with_borrow(|(parts, _)| parts[1] == v) {
            // SAFETY: The test's live shadow.
            let sprites = unsafe { (*v.0.as_ptr()).sprite_seq };
            assert_eq!(sprites.count, 2);
            let sprite = |sprite, pal| PalSpriteID { sprite, pal };
            assert_eq!(
                sprites.seq[..3],
                [sprite(1001, 0), sprite(1002, 0), sprite(2003, 63)]
            );
            // The rotor stands still, and its image is stored before the shadow moves.
            let mut rotor = crate::vehicle_base::VehicleSpriteSeq::EMPTY;
            rotor.set(crate::sprites::SPR_ROTOR_STOPPED);
            let part = PARTS.with_borrow(|(parts, _)| parts[2]);
            assert_eq!(part.sprite_seq(), rotor);
            moved("shadow", 1, (1, 0, 0));
        } else {
            moved("rotor", 2, (1, 0, 1 + 5));
        }
    }
    fn moved(name: &'static str, part: usize, position: (i32, i32, i32)) {
        PARTS.with_borrow_mut(|(parts, calls)| {
            let v = parts[part];
            assert_eq!((v.x_pos(), v.y_pos(), v.z_pos()), position, "{name}");
            calls.push(name);
        });
    }
    crate::services_assert::isolate_test!(isolate_test_record);
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    let leaves = helicopter_tables(shared_over(&map), images);
    bind_with_screen();
    observe_updates(see);
    let v = aircraft_of_parts(3);
    v.base()
        .set_subtype(super::AircraftSubType::AIR_HELICOPTER.to_underlying());
    v.base().set_direction(Direction::DIR_N);
    v.base().set_spritenum(0xFD); // CUSTOM_VEHICLE_SPRITENUM
    let shadow = v.base().next().unwrap();
    for (part, first, palette, count) in [(v.base(), 3001, 51, 1), (shadow, 2001, 61, 3)] {
        // SAFETY: The test's live records.
        let sprites = unsafe { &mut (*part.0.as_ptr()).sprite_seq };
        for i in 0..3 {
            sprites.seq[i as usize] = PalSpriteID {
                sprite: first + i,
                pal: palette + i,
            };
        }
        sprites.count = count;
    }
    PARTS.set((vec![v.base(), shadow, shadow.next().unwrap()], Vec::new()));
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    w.set_aircraft_position(v, 1, 0, 1);
    assert_eq!(PARTS.take().1, ["aircraft", "shadow", "rotor"]);
    assert_eq!(take_checks(), []);
}
/// The leaf table over `shared` of a helicopter of engine 0, whose file gives it a stack of the
/// sprites that `images` answers.
fn helicopter_tables(
    shared: &'static Services,
    images: extern "C" fn() -> *const crate::newgrf_spritegroup::Services,
) -> Leaves {
    use crate::vehicle_type::VehicleType;
    let mut leaves = crate::test_tables::AIRCRAFT_LEAVES;
    leaves.shared = shared;
    let mut engine = crate::engine::Lifecycle::default();
    engine.r#type = VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info_type = VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info = crate::engine::records::VehicleInfo {
        aircraft: crate::engine::records::AircraftVehicleInfo::default(),
    };
    engine.info.misc_flags = crate::engine_type::EngineMiscFlags::from_element(
        crate::engine_type::EngineMiscFlag::SpriteStack,
    )
    .base();
    let engine: *mut _ = Box::leak(Box::new(engine));
    crate::newgrf_vehicle::give_test_group(engine);
    let pool =
        crate::test_kit::TestEngines::one(crate::engine_type::EngineID::from_base(0), engine);
    RESOLVER.set(crate::test_kit::leak(
        crate::newgrf_vehicle::TEST_TABLE
            .with_capabilities(crate::test_kit::leak(
                crate::engine_capabilities::test_table_with_shared(shared).with_pool(pool),
            ))
            .with_shared(shared)
            .with_sprite_groups(images),
    ));
    leaves.vehicle = crate::test_kit::leak(crate::vehicle::VehicleServices {
        engine_pool: pool,
        newgrf: resolver(),
        ..crate::test_tables::VEHICLE
    });
    leaves
}
/// A shared table over `map`, whose movement table reaches the same map.
fn shared_over(map: &crate::map_func::fixture::TestMap) -> &'static Services {
    crate::test_kit::leak(Services {
        movement: crate::test_kit::leak(crate::movement::MovementServices {
            shared: crate::test_kit::leak(*map.shared()),
            ..crate::test_tables::MOVEMENT
        }),
        ..*map.shared()
    })
}

/// The stations and the order of the range test.
mod range {
    use super::{Direction, Leaves, Services, fly_tables};
    use crate::order_type::OrderType;
    use crate::station_type::{StationFacilities, StationFacility, StationID};
    use crate::tile_type::TileIndex;
    use crate::vehicle::VehicleRef;
    use crate::vehicle::lifecycle::tests::tables;

    pub(super) extern "C" fn local() -> u8 {
        3
    }
    /// Give `b` a list of one order, to station 1, which is also its current one, so that it
    /// stays unchanged.
    #[expect(unsafe_code, reason = "stores to the test's own record")]
    pub(super) fn order_station_1(b: VehicleRef) {
        let order = crate::orders::Order::new(
            OrderType::OT_GOTO_STATION.to_underlying(),
            0,
            crate::order_type::DestinationID::from_base(1),
        );
        tables::one_order(b, order);
        // SAFETY: The test's live record.
        unsafe { (*(*b.0.as_ptr()).orders).current_order = order };
    }

    /// Station 0 at tile 0 and station 1 at `destination`, each with an airport of type 0, as
    /// far as their bits in `validity` are set.
    pub(super) fn stations(
        destination: u32,
        validity: u8,
        owner: crate::company_type::Owner,
    ) -> crate::test_kit::TestStations {
        let mut stations = crate::test_kit::TestStations::new();
        for (id, tile) in [(0, 0), (1, destination)] {
            if validity >> id & 1 == 0 {
                continue;
            }
            stations.add(StationID::from_base(id), |st| {
                crate::base_station_base::set_owner(st, owner);
                crate::base_station_base::set_facilities(
                    st,
                    StationFacilities::from_element(StationFacility::Airport),
                );
                super::super::Airport::set_area(
                    st,
                    crate::tilearea::TileArea::new(TileIndex::from_base(tile), 7, 7),
                );
                super::super::Airport::set_type(st, 0);
                super::super::Airport::set_rotation(st, Direction::DIR_N);
            });
        }
        stations
    }

    /// [`fly_tables`] over `shared`, with the calls a move makes.
    #[expect(unsafe_code, reason = "names the leaked vehicle table")]
    pub(super) fn leaves(shared: &'static Services) -> Leaves {
        let leaves = fly_tables(shared);
        crate::vehicle::viewport::testing::bind_dedicated();
        // SAFETY: `fly_tables` leaks the vehicle table it names.
        let vehicles = unsafe { &*leaves.vehicle };
        tables::bind_scheduler(
            vehicles,
            crate::vehicle::scheduler::SchedulerServices::TEST_TABLE,
        );
        leaves
    }
}

/// `AircraftEventHandler`'s "destination too far" test, over the ranges, distances, states,
/// flags and valid stations the pinned bodies were compared on. In the air, `ENDTAKEOFF` to
/// `HELIENDLANDING`, the flag is cleared. On the ground an aircraft with a range compares it with
/// the squared distance of the two airports, and keeps the flag when either station is invalid.
/// A change of the flag marks the start/stop button; setting it also raises the event and the
/// advice, and clearing it deletes the advice.
#[test]
#[expect(
    unsafe_code,
    reason = "sets up the child's stations, airport and orders"
)]
fn event_handler_reports_a_destination_out_of_range_once() {
    use crate::news_func::testing::Effect;
    use crate::station_type::StationID;
    use range::{leaves, local, order_station_1, stations};
    static MACHINE: AirportFTAClass = machine(&[&[node(AirportMovementStates::TO_ALL)]]);
    crate::services_assert::isolate_test!(isolate_test_record);
    let _ai = crate::ai::tests::Fixture::new();
    crate::ai::tests::company(3, true);
    SPEED.set(crate::newgrf_callbacks::CALLBACK_FAILED);
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    // SAFETY: The child's own static array of specs.
    unsafe {
        let spec = crate::newgrf_airport::AirportSpec::get_without_override(0);
        (*spec).fsm = Some(&MACHINE);
        (*spec).enabled = true;
        (*spec).grf_prop.override_id =
            u16::from(crate::airport::AirportTypes::AT_INVALID.to_underlying());
    }
    let v = aircraft_of_parts(2);
    let b = v.base();
    b.set_subtype(super::AircraftSubType::AIR_AIRCRAFT.to_underlying());
    b.set_owner(crate::company_type::CompanyID::from_base(3));
    b.set_direction(Direction::DIR_N);
    order_station_1(b);

    let mut cases = 0;
    for (destination, validity) in [0_u32, 1, 4, 8]
        .into_iter()
        .flat_map(|d| (0..4_u8).map(move |v| (d, v)))
    {
        let stations = stations(destination, validity, b.owner());
        let mut shared = *shared_over(&map);
        shared.station_pool = stations.slot();
        shared.local_company = local;
        let shared = crate::test_kit::leak(shared);
        let airports = crate::newgrf_airport::Services::with_shared(shared);
        crate::newgrf_airport::exchange(crate::test_kit::leak(airports));
        let leaves = leaves(shared);
        // SAFETY: The table outlives its use below.
        let w = unsafe { World::<false>::new(&raw const leaves) };
        for (range, state, flag) in [0, 1, 16, 64, u32::MAX].into_iter().flat_map(|r| {
            [1, 10, 12, 14, 18]
                .into_iter()
                .flat_map(move |s| [0, 1].map(|f| (r, s, f)))
        }) {
            v.set_cached_max_range_sqr(range);
            v.set_state(state);
            v.set_flags(flag);
            v.set_targetairport(StationID::from_base(0));
            v.set_pos(0);
            v.set_previous_pos(0);
            b.set_coordinates(0, 0, 1);
            b.set_cur_speed(0);
            crate::news_func::testing::take();
            crate::window_func::testing::take();
            assert!(w.aircraft_event_handler(v, 0));

            let too_far = if (12..=18).contains(&state) {
                false
            } else if range != 0 && validity == 3 {
                destination * destination > range
            } else {
                flag == 1
            };
            let (set, cleared) = (too_far && flag == 0, !too_far && flag == 1);
            let case = format!(
                "range {range}, destination {destination}, state {state}, flag {flag}, validity {validity}"
            );
            assert_eq!(v.flags() & 1, u8::from(too_far), "{case}");
            let news = crate::news_func::testing::take();
            let count = |of: fn(&Effect) -> bool| news.iter().filter(|e| of(e)).count();
            assert_eq!(
                (
                    count(|e| matches!(e, Effect::ScriptEventNew(_))),
                    count(|e| matches!(e, Effect::News { .. })),
                    count(|e| matches!(e, Effect::DeleteVehicleNews(17, _))),
                ),
                (usize::from(set), usize::from(set), usize::from(cleared)),
                "{case}"
            );
            assert_eq!(
                crate::window_func::testing::take().len(),
                usize::from(set || cleared),
                "{case}"
            );
            cases += 1;
        }
    }
    assert_eq!(cases, 800);
    assert_eq!(take_checks(), []);
}

#[cfg(test)]
thread_local! {
    /// Recording effect-vehicle factory for aircraft crash and breakdown tests.
    static CREATED_EFFECTS: std::cell::RefCell<Vec<crate::vehicle::VehicleRef>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

extern "C" fn record_effect_vehicle(
    kind: crate::vehicle_type::VehicleType,
) -> crate::vehicle::VehicleRef {
    assert_eq!(kind, crate::vehicle_type::VehicleType::VEH_EFFECT);
    let rec = crate::vehicle_base::VehicleRecord::new(std::ptr::null_mut(), kind);
    let r = crate::vehicle::VehicleRef::of(rec);
    CREATED_EFFECTS.with_borrow_mut(|v| v.push(r));
    r
}

extern "C" fn empty_visits() -> *const crate::vehicle::visits::Services {
    static VISITS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *VISITS.get_or_init(|| {
        let loading = crate::test_kit::leak(crate::station_service::Loading {
            cargo: crate::test_kit::leak(crate::cargo_storage::Services {
                payment: &crate::test_tables::CARGO,
                shared: &crate::test_tables::SHARED,
            }),
            vehicle: &crate::test_tables::VEHICLE,
        });
        std::ptr::from_ref(crate::test_kit::leak(crate::vehicle::visits::Services {
            loading,
            ..crate::test_tables::VISITS
        })) as usize
    }) as *const crate::vehicle::visits::Services
}

fn bind_effect_recorder(
    map: &crate::map_func::fixture::TestMap,
    subtype: u8,
) -> (&'static Services, Leaves, *mut crate::engine::Lifecycle) {
    let vehicles = crate::test_kit::leak(crate::test_kit::TestVehicles::new());
    let mut shared = *shared_over(map);
    shared.vehicle_pool = vehicles.slot();
    let shared = crate::test_kit::leak(shared);
    let mut engine = crate::engine::Lifecycle::default();
    engine.r#type = crate::vehicle_type::VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info_type = crate::vehicle_type::VehicleType::VEH_AIRCRAFT;
    engine.vehicle_info = crate::engine::records::VehicleInfo {
        aircraft: crate::engine::records::AircraftVehicleInfo {
            subtype,
            ..Default::default()
        },
    };
    let engine_ptr: *mut _ = Box::leak(Box::new(engine));
    let pool =
        crate::test_kit::TestEngines::one(crate::engine_type::EngineID::from_base(0), engine_ptr);
    let veh = crate::test_kit::leak(crate::vehicle::VehicleServices {
        engine_pool: pool,
        new_vehicle: record_effect_vehicle,
        orders: crate::vehicle::lifecycle::tests::tables::orders,
        visits: empty_visits,
        ..crate::test_tables::VEHICLE
    });
    let mut leaves = crate::test_tables::AIRCRAFT_LEAVES;
    leaves.shared = shared;
    leaves.vehicle = veh;
    crate::effect::bind_for_test(shared, veh);
    crate::vehicle::viewport::testing::bind_dedicated();
    (shared, leaves, engine_ptr)
}

fn crash_test_station() -> crate::test_kit::TestStations {
    let mut stations = crate::test_kit::TestStations::new();
    stations.add(crate::station_type::StationID::from_base(0), |st| {
        crate::base_station_base::set_owner(st, crate::company_type::CompanyID::from_base(0));
        crate::base_station_base::set_facilities(
            st,
            crate::station_type::StationFacilities::from_element(
                crate::station_type::StationFacility::Airport,
            ),
        );
        super::Airport::set_area(
            st,
            crate::tilearea::TileArea::new(crate::tile_type::TileIndex::from_base(1), 4, 4),
        );
        super::Airport::set_type(st, 0);
    });
    stations
}

/// `MaybeCrashAirplane` (`aircraft_cmd.cpp`): zero draws when disabled on a normal strip,
/// strict `gb(random(), 0, 22) > prob` survival at `prob + 1`, 22-bit masking with high bits set
/// at `prob`, and the 3276 short-strip fast-jet threshold even when `plane_crashes == 0`.
#[test]
#[expect(
    unsafe_code,
    reason = "sets up isolated airport specs, engine subtype and station fixtures"
)]
fn maybe_crash_airplane_enforces_threshold_and_22_bit_mask() {
    use crate::random_func::testing::GAME;
    use crate::station_type::StationID;
    use crate::vehicle_base::VehState;
    static NORMAL_FTA: AirportFTAClass = machine(&[&[node(AirportMovementStates::TO_ALL)]]);
    static SHORT_FTA: AirportFTAClass = AirportFTAClass {
        flags: AirportFTAClassFlags::from_element(AirportFTAClassFlag::ShortStrip),
        ..machine(&[&[node(AirportMovementStates::TO_ALL)]])
    };
    crate::services_assert::isolate_test!(isolate_test_record);
    let _ai = crate::ai::tests::Fixture::new();
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    let (base_shared, mut leaves, engine_ptr) = bind_effect_recorder(&map, 0);
    let stations = crash_test_station();
    let shared = crate::test_kit::leak(Services {
        station_pool: stations.slot(),
        local_company: range::local,
        ..*base_shared
    });
    crate::newgrf_airport::exchange(crate::test_kit::leak(
        crate::newgrf_airport::Services::with_shared(shared),
    ));
    leaves.shared = shared;
    // SAFETY: Isolated child process's airport spec table and leaked tables.
    unsafe {
        let spec = crate::newgrf_airport::AirportSpec::get_without_override(0);
        (*spec).fsm = Some(&NORMAL_FTA);
        (*spec).enabled = true;
        (*spec).grf_prop.override_id =
            u16::from(crate::airport::AirportTypes::AT_INVALID.to_underlying());
    }
    // SAFETY: The leaked tables outlive the test.
    let w = unsafe { World::<false>::new(&raw const leaves) };
    let check = |crashes_setting: u8, draw: u32, expected_draws: u32, crashed: bool| {
        crate::settings_type::settings_game()
            .vehicle
            .plane_crashes
            .set(crashes_setting);
        let v = aircraft_of_parts(2);
        v.set_targetairport(StationID::from_base(0));
        v.base()
            .set_owner(crate::company_type::CompanyID::from_base(0));
        CREATED_EFFECTS.take();
        crate::news_func::testing::take();
        GAME.set(draw, 0);
        w.maybe_crash_airplane(v);
        assert_eq!(GAME.taken(), expected_draws);
        assert_eq!(v.base().vehstatus().test(VehState::Crashed), crashed);
        assert_eq!(CREATED_EFFECTS.take().len(), usize::from(crashed));
    };

    // plane_crashes == 0 on a normal strip draws nothing; plane_crashes == 1 => prob = 21.
    check(0, 0, 0, false);
    check(1, 22, 1, false);
    check(1, 0xFFC0_0015, 2, true); // low 22 bits == 21 <= 21; Crash draws once more.

    // ShortStrip + AIR_FAST uses prob = 3276 even when plane_crashes == 0.
    // SAFETY: Isolated child's airport spec and leaked engine record.
    unsafe {
        (*crate::newgrf_airport::AirportSpec::get_without_override(0)).fsm = Some(&SHORT_FTA);
        (*engine_ptr).vehicle_info.aircraft.subtype =
            super::AircraftSubTypeBits::AIR_FAST.to_underlying();
    }
    check(0, 3277, 1, false);
    check(0, 0xFFC0_0CCC, 2, true); // low 22 bits == 0xCCC == 3276.
    assert_eq!(take_checks(), []);
}

/// `HandleAircraftSmoke` and `UpdateAircraftSpeed` (`aircraft_cmd.cpp`): smoke spawns only when
/// `!mode && (tick_counter & 0x0F) == 0`, landed speed `< 10` clears `AircraftBroken` and
/// `breakdown_ctr` (while speed `10` keeps smoking), and airborne broken speed decelerates
/// gradually rather than clamping straight to `SPEED_LIMIT_BROKEN`.
#[test]
fn handle_aircraft_smoke_and_breakdown_deceleration_match_original() {
    use crate::vehicle_base::{VehState, VehStates};
    crate::services_assert::isolate_test!(isolate_test_record);
    let map = crate::map_func::fixture::TestMap::new(6, 6);
    let _ = bind_effect_recorder(&map, 0);
    crate::window_func::testing::take();
    let v = aircraft_of_parts(2);
    let b = v.base();
    b.set_direction(Direction::DIR_N);
    b.set_vehstatus(VehStates::from_element(VehState::AircraftBroken));
    b.set_breakdown_ctr(77);
    b.set_cur_speed(319);

    // Non-multiple-of-16 tick and non-first call (`mode = true`) emit no smoke.
    b.set_tick_counter(15);
    CREATED_EFFECTS.take();
    World::<false>::handle_aircraft_smoke(v, false);
    assert_eq!(CREATED_EFFECTS.take().len(), 0);

    b.set_tick_counter(16);
    World::<false>::handle_aircraft_smoke(v, true);
    assert_eq!(CREATED_EFFECTS.take().len(), 0);

    // First call on tick % 16 == 0 emits smoke at airborne speed and at landed speed 10.
    World::<false>::handle_aircraft_smoke(v, false);
    assert_eq!(CREATED_EFFECTS.take().len(), 1);

    b.set_cur_speed(10);
    World::<false>::handle_aircraft_smoke(v, false);
    assert_eq!(CREATED_EFFECTS.take().len(), 1);
    assert!(b.vehstatus().test(VehState::AircraftBroken));
    assert_eq!(b.breakdown_ctr(), 77);

    // Speed 9 (< 10) clears AircraftBroken and breakdown_ctr without emitting smoke.
    b.set_cur_speed(9);
    World::<false>::handle_aircraft_smoke(v, false);
    assert_eq!(CREATED_EFFECTS.take().len(), 0);
    assert!(!b.vehstatus().test(VehState::AircraftBroken));
    assert_eq!(b.breakdown_ctr(), 0);

    // Broken aircraft above SPEED_LIMIT_BROKEN (320) decelerates gradually (`cur - max(1, cur^2/16384 / plane_speed)`).
    b.set_vehstatus(VehStates::from_element(VehState::AircraftBroken));
    b.set_cached_max_speed(800);
    b.set_acceleration(20);
    b.set_subspeed(0);
    b.set_progress(0);
    crate::settings_type::settings_game()
        .vehicle
        .plane_speed
        .set(1);
    b.set_cur_speed(400);
    let _ = World::<false>::update_aircraft_speed(v, 800, true);
    assert_eq!(b.cur_speed(), 391);

    crate::settings_type::settings_game()
        .vehicle
        .plane_speed
        .set(4);
    b.set_cur_speed(400);
    b.set_subspeed(0);
    let _ = World::<false>::update_aircraft_speed(v, 800, true);
    assert_eq!(b.cur_speed(), 398);

    // Below the broken speed cap, acceleration caps at SPEED_LIMIT_BROKEN (320).
    crate::settings_type::settings_game()
        .vehicle
        .plane_speed
        .set(1);
    b.set_cur_speed(319);
    b.set_subspeed(0);
    let _ = World::<false>::update_aircraft_speed(v, 800, true);
    assert_eq!(b.cur_speed(), super::SPEED_LIMIT_BROKEN);
    assert_eq!(take_checks(), []);
}
