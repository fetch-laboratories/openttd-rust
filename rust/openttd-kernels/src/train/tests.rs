/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Unit tests of the train bodies against expectations read from `train_cmd.cpp`.
#![deny(unsafe_code)]

/// `Train::From`'s type assertion holds the handle constructor: a road vehicle fails it once,
/// a train passes it and its handle carries the record's train owner.
mod handle_tests {
    use crate::vehicle::VehicleRef;
    use crate::vehicle_type::VehicleType;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Failed native assertions seen by the isolated child.
    static FAILED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    #[allow(
        unsafe_code,
        reason = "stores the train owner to the test's fresh record"
    )]
    fn from_vehicle_asserts_the_vehicle_type_and_carries_the_train_owner() {
        if crate::services_assert::isolate_test_check(
            "train::tests::handle_tests::from_vehicle_asserts_the_vehicle_type_and_carries_the_train_owner",
            record_failure,
        ) {
            return;
        }
        let record = |kind| {
            VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                kind,
            ))
        };
        let train = record(VehicleType::VEH_TRAIN);
        // SAFETY: The test's fresh record, which it leaks.
        let owner = unsafe { (*train.0.as_ptr()).train };
        let handle = super::super::Handle::from_vehicle(train);
        assert_eq!((handle.record, handle.owner), (train.0.as_ptr(), owner));
        assert_eq!(FAILED.load(Ordering::Relaxed), 0);
        let _ = super::super::Handle::from_vehicle(record(VehicleType::VEH_ROAD));
        assert_eq!(FAILED.load(Ordering::Relaxed), 1);
    }
}

/// The bodies of `train_cmd.cpp` whose effects no scenario compares: the fatal paths, the
/// arrival news and events and the crash events, through recording tables. Each expectation
/// is read from the original body.
#[cfg(test)]
mod bodies {
    use super::super::*;
    use crate::command_type::{DoCommandFlag, DoCommandFlags};
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::news_type::{NewsFlag, NewsFlags, NewsReference, NewsStyle};
    use crate::script_event::ScriptEventType;
    use crate::strings_type::StringID;
    use crate::test_tables::{GROUND_VEHICLE, SHARED, TRAIN_LEAVES, VEHICLE};
    use crate::vehicle::lifecycle::tests::tables;
    use std::cell::Cell;

    const VEHICLE_ID: VehicleID = VehicleID::from_base(17);
    const LOCAL: CompanyID = CompanyID::from_base(3);
    const TILE: TileIndex = TileIndex::from_base(100);
    const STATION: StationID = StationID::from_base(55);
    const REACHED: i32 = 43;
    const NOT_REACHED: i32 = 41;

    thread_local! {
        /// The arrival's station, and its `had_vehicle_of_type` at the first news effect.
        static STOPPED_AT: Cell<*mut crate::base_station_base::BaseStation> =
            const { Cell::new(std::ptr::null_mut()) };
        static HAD_AT_NEWS: Cell<Option<u8>> = const { Cell::new(None) };
        /// The station's `had_vehicle_of_type` before the arrival.
        static HAD_BEFORE: Cell<u8> = const { Cell::new(0) };
        static ARRIVAL: Cell<*const (Vec<Effect>, Handle)> = const { Cell::new(std::ptr::null()) };
    }

    extern "C" fn newgrf() -> *const crate::newgrf_vehicle::Services {
        thread_local! {
            static TABLE: &'static crate::newgrf_vehicle::Services =
                Box::leak(Box::new(crate::newgrf_vehicle::TEST_TABLE));
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }
    extern "C" fn local_company() -> u8 {
        LOCAL.base()
    }
    extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}
    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        std::process::exit(NOT_REACHED);
    }
    /// The environment variable that holds a child's case.
    const CHILD: &str = "OPENTTD_TRAIN_BODY_CHILD";

    /// Run the named test's body in a child with `case` in `CHILD`, requiring `code`; in the
    /// child, return its case.
    fn in_child(name: &str, case: &str, code: i32) -> Option<String> {
        if let Some(case) = std::env::var_os(CHILD) {
            return Some(case.into_string().unwrap());
        }
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env(CHILD, case)
            .env(crate::services_assert::ISOLATED_CHILD, "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(code), "{name} case {case}");
        None
    }

    /// A train record of `owner` with `subtype`, its train and ground owners, a current
    /// order, and the tables of one entry over this thread's 16 by 16 clear map.
    struct Fixture {
        record: *mut crate::vehicle_base::VehicleRecord,
        /// The map's base tile layouts, which the fixture leaks.
        base: *mut crate::map_func::BaseTileLayout,
        leaves: &'static Leaves,
        shared: &'static Services,
    }
    impl Fixture {
        #[allow(unsafe_code, reason = "stores to the fixture's fresh record")]
        fn new(
            owner: Owner,
            subtype: u8,
            shared: &Services,
            vehicle: &crate::vehicle::VehicleServices,
        ) -> Self {
            let base: Box<[crate::map_func::BaseTileLayout]> = (0..256)
                .map(|_| crate::map_func::BaseTileLayout {
                    r#type: 0,
                    height: 0,
                    m2: 0,
                    m1: 0,
                    m3: 0,
                    m4: 0,
                    m5: 0,
                })
                .collect();
            let extended: Box<[crate::map_func::ExtendedTileLayout]> = (0..256)
                .map(|_| crate::map_func::ExtendedTileLayout {
                    m6: 0,
                    m7: 0,
                    m8: 0,
                })
                .collect();
            let base: *mut crate::map_func::BaseTileLayout = Box::into_raw(base).cast();
            crate::map_func::fixture::set(
                crate::map_func::TileTypeAllocation {
                    base,
                    extended: Box::into_raw(extended).cast(),
                    count: 256,
                    assertions: false,
                },
                4,
            );
            let shared = Box::leak(Box::new(Services {
                map: crate::map_func::fixture::statics(),
                movement: Box::leak(Box::new(crate::movement::MovementServices {
                    ..crate::test_tables::MOVEMENT
                })),
                ..*shared
            }));
            let leaves = Box::leak(Box::new(Leaves {
                vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                    newgrf,
                    ..*vehicle
                })),
                ..TRAIN_LEAVES
            }));
            let record = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                VehicleType::VEH_TRAIN,
            );
            // SAFETY: A fresh record, which the test owns.
            unsafe {
                (*record).index = VEHICLE_ID;
                (*record).owner = owner;
                (*record).tile = TILE;
                (*record).subtype = subtype;
                (*record).direction = crate::direction_type::Direction::DIR_NE;
            }
            Self {
                record,
                base,
                leaves,
                shared,
            }
        }
        fn train(&self) -> Handle {
            Handle::from_record(self.record.cast())
        }
        fn game(&self) -> Game<'static> {
            Game::new(self.leaves, self.shared)
        }
    }
    /// A front engine's subtype: `SetFrontEngine` and `SetEngine`.
    fn front_engine() -> u8 {
        crate::ground_vehicle::set_engine(crate::ground_vehicle::set_front_engine(0))
    }

    /// `Train::ConsistChanged` asserts `IsFrontEngine() || IsFreeWagon()` before it reads
    /// the consist: a wagon in a chain fails it, and the child ends at that assertion.
    #[test]
    fn consist_changed_of_a_wagon_in_a_chain_fails_its_first_assertion() {
        if crate::services_assert::isolate_test_exit(
            "train::tests::bodies::consist_changed_of_a_wagon_in_a_chain_fails_its_first_assertion",
        ) {
            return;
        }
        let f = Fixture::new(LOCAL, 0, &SHARED, &VEHICLE);
        f.game().consist_changed(f.train(), CCF_ARRANGE);
    }

    /// `Train::Tick` (`train_cmd.cpp`) counts the tick of every part, then opens
    /// `PFE_GL_TRAINS` for a front engine only: here a stopped one, whose two
    /// `TrainLocoHandler` calls return at the stop test. A wagon opens none.
    #[test]
    #[allow(unsafe_code, reason = "stores to the fixture's record")]
    fn tick_times_a_front_engine_after_its_tick_count() {
        use crate::framerate_type::{
            PerformanceElement as E,
            testing::{Effect, sampling, take},
        };
        thread_local! {
            static RECORD: Cell<*mut crate::vehicle_base::VehicleRecord> =
                const { Cell::new(std::ptr::null_mut()) };
        }
        /// `(tick_counter, current_order_time)` of the fixture's train.
        fn counts() -> i64 {
            let v = crate::vehicle::VehicleRef::of(RECORD.get());
            i64::from(v.tick_counter()) * 1_000 + i64::from(v.current_order_time())
        }
        let f = Fixture::new(LOCAL, front_engine(), &SHARED, &VEHICLE);
        // SAFETY: The fixture's fresh record.
        unsafe {
            (*f.record).vehstatus = crate::vehicle_base::VehStates::from_element(VehState::Stopped);
        }
        RECORD.set(f.record);
        let samples = sampling(counts, || assert!(f.game().tick(f.train())));
        assert_eq!(
            take(),
            [
                Effect::AccumulatorBegin(E::PFE_GL_TRAINS),
                Effect::AccumulatorEnd(E::PFE_GL_TRAINS),
            ]
        );
        // The scope opens after the tick count and ends after the order time count.
        assert_eq!(samples, [1_000, 1_001]);
        let wagon = Fixture::new(LOCAL, 0, &SHARED, &VEHICLE);
        assert!(wagon.game().tick(wagon.train()));
        assert_eq!(take(), []);
        // SAFETY: The wagon fixture's live record.
        assert_eq!(unsafe { (*wagon.record).tick_counter }, 1);
    }

    /// `Train::UpdateSpeed` switches on the acceleration model with `default: NOT_REACHED()`:
    /// a model other than `AM_ORIGINAL` and `AM_REALISTIC` takes the native unreachable path.
    #[test]
    #[allow(unsafe_code, reason = "binds the native assertion policy in the child")]
    fn update_speed_of_an_unknown_acceleration_model_takes_the_native_unreachable_path() {
        static MODEL: u8 = 2;
        if in_child(
            "train::tests::bodies::update_speed_of_an_unknown_acceleration_model_takes_the_native_unreachable_path",
            "model 2",
            NOT_REACHED,
        )
        .is_none()
        {
            return;
        }
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            train_acceleration_model: &raw const MODEL,
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let f = Fixture::new(
            LOCAL,
            front_engine(),
            &Services {
                settings,
                not_reached,
                ..SHARED
            },
            &VEHICLE,
        );
        // SAFETY: The fixture's shared table is leaked and its map statics belong to this
        // thread, which runs every assertion of the child.
        unsafe { crate::services_assert::bind_test_policy(no_assertion, f.shared) };
        f.game().update_speed(f.train());
    }

    /// `GetTrainStopLocation` switches on the stop location with `default: NOT_REACHED()`: an
    /// order to stop at this station whose stop location is the out-of-range `End` takes the
    /// native unreachable path, after the platform lengths.
    #[test]
    #[allow(
        unsafe_code,
        reason = "stores the order to the fixture's record and binds the native assertion policy"
    )]
    fn get_train_stop_location_of_an_unknown_stop_location_takes_the_native_unreachable_path() {
        if in_child(
            "train::tests::bodies::get_train_stop_location_of_an_unknown_stop_location_takes_the_native_unreachable_path",
            "stop location 3",
            NOT_REACHED,
        )
        .is_none()
        {
            return;
        }
        let f = Fixture::new(
            LOCAL,
            front_engine(),
            &Services {
                station_pool: crate::test_kit::TestStations::one(STATION, |_| ()).0,
                not_reached,
                ..SHARED
            },
            &VEHICLE,
        );
        // SAFETY: The fixture's live record and order.
        unsafe {
            let order = &mut (*(*f.record).orders).current_order;
            order.r#type = OrderType::OT_GOTO_STATION.to_underlying()
                | (OrderStopLocation::End.to_underlying() << 4);
            order.dest = STATION.base();
            crate::services_assert::bind_test_policy(no_assertion, f.shared);
        }
        f.game().get_train_stop_location(STATION, TILE, f.train());
    }

    /// `Train::GetCurrentMaxSpeed` outside a station. Under realistic acceleration the first
    /// part in a depot ends the loop with a limit of 61; a visible part in a wormhole takes the
    /// bridge's speed; the order's speed of 160 limits the rest. The original model starts from
    /// the track speed of 200, the realistic one from the curve speed of 180.
    #[test]
    #[expect(unsafe_code, reason = "stores to the fixture's ground cache")]
    fn current_max_speed_in_a_depot_and_on_a_bridge() {
        const BRIDGE_TYPE: u8 = 9;
        thread_local! {
            static MODEL: Cell<u8> = const { Cell::new(0) };
        }
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let bridge = crate::bridge::bridge_spec(u32::from(BRIDGE_TYPE));
        let bridge_speed = bridge.speed();
        bridge.set_speed(90);
        let settings = crate::settings_type::SettingAddresses {
            train_acceleration_model: MODEL.with(Cell::as_ptr).cast_const(),
            ..crate::settings_type::SettingAddresses::NULL
        };
        let f = Fixture::new(
            LOCAL,
            front_engine(),
            &Services {
                settings: &raw const settings,
                ..SHARED
            },
            &VEHICLE,
        );
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        // A bridge head: the bridge bit of `m5`, and the type in bits 2 to 5 of `m6`.
        map.set_tile_type(TILE, TileType::MP_TUNNELBRIDGE);
        map.set_m5(TILE, 1 << 7);
        map.set_m6(TILE, BRIDGE_TYPE << 2);
        let v = f.train();
        // SAFETY: The fixture's live ground owner.
        unsafe { (*v.vehicle().ground()).cache.cached_max_track_speed = 200 };
        v.vehicle().set_cur_speed(100);
        v.set_cached_max_curve_speed(180);
        crate::orders::current_order(v.vehicle()).set_max_speed(160);
        for (model, in_depot) in [(0, 160), (1, 61)] {
            MODEL.set(model);
            for (track, hidden, speed) in [
                (TrackBits::TRACK_BIT_X, false, 160),
                (TrackBits::TRACK_BIT_WORMHOLE, true, 160),
                (TrackBits::TRACK_BIT_WORMHOLE, false, 90),
                (TrackBits::TRACK_BIT_DEPOT, false, in_depot),
            ] {
                v.set_track(track);
                v.vehicle().set_vehstatus(if hidden {
                    crate::vehicle_base::VehStates::from_element(VehState::Hidden)
                } else {
                    crate::vehicle_base::VehStates::from_base(0)
                });
                assert_eq!(
                    f.game().get_current_max_speed(v),
                    speed,
                    "model {model}, track {track:?}, hidden {hidden}"
                );
            }
        }
        bridge.set_speed(bridge_speed);
    }

    /// `new ScriptEventStationFirstVehicle(st->index, v->index)`, field by field.
    const FIRST_VEHICLE: ScriptEvent = ScriptEvent {
        r#type: ScriptEventType::ET_STATION_FIRST_VEHICLE,
        vehicle: VEHICLE_ID.base(),
        other_vehicle: 0,
        tile: 0,
        crash_reason: CrashReason::from_underlying(0),
        victims: 0,
        button: 0,
        station: STATION.base(),
        subsidy: 0,
        industry: 0,
        engine: 0,
        town: 0,
        unique_id: 0,
        page: 0,
        element: 0,
        company: 0,
        other_company: 0,
        value: 0,
        text: std::ptr::null(),
        text_length: 0,
    };
    /// The arrival's station bits.
    fn had() -> u8 {
        crate::base_station_base::had_vehicle_of_type(STOPPED_AT.get()).to_underlying()
    }
    /// Record the station's bits at the first effect: the bit is stored before the news.
    fn first_effect(_: &Effect) {
        if HAD_AT_NEWS.get().is_none() {
            HAD_AT_NEWS.set(Some(had()));
        }
    }
    /// `v->BeginLoading()` follows the news, the events and the view window: its first
    /// service ends the child after checking them and the train's fields.
    #[allow(unsafe_code, reason = "reads the arrival the test set")]
    extern "C" fn arrival_visits() -> *const crate::vehicle::visits::Services {
        // SAFETY: The test set the expectation before the call.
        let (expected, train) = unsafe { &*ARRIVAL.get() };
        let windows = crate::window_func::testing::take();
        let ok = take() == *expected
            && windows
                == [crate::window_func::testing::Effect::SetWindowDirty(
                    WindowClass::WC_VEHICLE_VIEW,
                    WindowNumber::from_base(VEHICLE_ID.base() as i32),
                )]
            && train.force_proceed() == TrainForceProceeding::TFP_NONE
            && train.vehicle().last_station_visited() == STATION
            // The arrival sets the train bit and keeps every other vehicle type's.
            && had() == HAD_BEFORE.get() | StationHadVehicleOfType::HVOT_TRAIN.to_underlying()
            && HAD_AT_NEWS.get() == (!expected.is_empty()).then(had);
        std::process::exit(if ok { REACHED } else { 1 });
    }

    /// `TrainEnterStation`: the last station visited, then on a first train the station bit,
    /// the vehicle news `STR_NEWS_FIRST_TRAIN_ARRIVAL` with the station, `ArrivalCompany` for
    /// the local company and `ArrivalOther` otherwise, the owner's AI event and the game
    /// event; then `force_proceed`, the vehicle view window and `BeginLoading`. A station
    /// that had another vehicle type still reports its first train; one that had a train
    /// gets no news or event.
    #[test]
    fn train_enter_station_reports_a_first_arrival_before_loading() {
        let mut child = None;
        for case in ["3 0", "4 0", "3 4", "3 6"] {
            child = in_child(
                "train::tests::bodies::train_enter_station_reports_a_first_arrival_before_loading",
                case,
                REACHED,
            );
            if child.is_some() {
                break;
            }
        }
        let Some(case) = child else {
            return;
        };
        let (owner, had) = case.split_once(' ').unwrap();
        let (owner, had) = (
            CompanyID::from_base(owner.parse().unwrap()),
            had.parse::<u8>().unwrap(),
        );
        HAD_BEFORE.set(had);
        let (station_pool, station) = crate::test_kit::TestStations::one(STATION, |st| {
            crate::base_station_base::set_had_vehicle_of_type(
                st,
                StationHadVehicleOfType::from_underlying(had),
            );
        });
        STOPPED_AT.set(station);
        let f = Fixture::new(
            owner,
            front_engine(),
            &Services {
                local_company,
                station_pool,
                ..SHARED
            },
            &crate::vehicle::VehicleServices {
                visits: arrival_visits,
                ..VEHICLE
            },
        );
        f.train()
            .set_force_proceed(TrainForceProceeding::TFP_SIGNAL);
        let expected = if had & StationHadVehicleOfType::HVOT_TRAIN.to_underlying() == 0 {
            vec![
                Effect::News {
                    headline: encoded(
                        STR_NEWS_FIRST_TRAIN_ARRIVAL.base(),
                        &[Param::N(u64::from(STATION.base()))],
                    ),
                    r#type: if owner == LOCAL {
                        NewsType::ArrivalCompany
                    } else {
                        NewsType::ArrivalOther
                    },
                    style: NewsStyle::Thin,
                    flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
                    ref1: NewsReference::Vehicle(VEHICLE_ID),
                    ref2: NewsReference::Station(STATION),
                    data: None,
                    advice_type: AdviceType::Invalid,
                },
                Effect::ScriptEventNew(FIRST_VEHICLE),
                Effect::ScriptEventNew(FIRST_VEHICLE),
            ]
        } else {
            Vec::new()
        };
        ARRIVAL.set(Box::leak(Box::new((expected, f.train()))));
        take();
        crate::window_func::testing::take();
        crate::news_func::testing::observe(Some(first_effect));
        f.game().train_enter_station(f.train(), STATION);
    }

    /// A ground vehicle table whose vehicles' base `Crash` kills every passenger, with `slot`
    /// called where it marks each part.
    fn crash_physics(slot: fn(&str, VehicleRef)) -> &'static crate::ground_vehicle::Services {
        let shared = Box::leak(Box::new(Services {
            random: tables::random_max,
            ..SHARED
        }));
        Box::leak(Box::new(crate::ground_vehicle::Services {
            vehicle: tables::vehicles(&tables::Parts::new(shared, slot)),
            ..GROUND_VEHICLE
        }))
    }

    thread_local! {
        static PBS: Cell<*const crate::pbs::PbsServices> = const { Cell::new(std::ptr::null()) };
        /// Each tile that `TryReserveRailTrack` marks before it reserves, with the effects
        /// recorded before it.
        static MARKED: std::cell::RefCell<Vec<(TileIndex, Vec<Effect>)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    extern "C" fn pbs_services(_: *const Services) -> *const crate::pbs::PbsServices {
        PBS.with(Cell::get)
    }
    extern "C" fn mark_dirty(tile: u32) {
        MARKED.with(|m| m.borrow_mut().push((TileIndex::from_base(tile), take())));
    }
    extern "C" fn hidden() -> bool {
        false
    }

    /// `TrainCrashed`: a train that is not crashed yet is crashed, then the owner's AI event
    /// and the game event report `CRASH_TRAIN` with the victims of `Crash()`; an already
    /// crashed train gets neither and counts no victims. Both then re-reserve the track
    /// under the consist: the part on a plain rail tile's `TRACK_X` reserves that track,
    /// after the events.
    #[test]
    #[allow(unsafe_code, reason = "stores to the fixture's map")]
    fn train_crashed_reports_the_crash_once_and_re_reserves_the_track() {
        let _cargo = tables::passengers_and_mail();
        crate::window_func::testing::take();
        for owner in [LOCAL, CompanyID::from_base(LOCAL.base() + 1)] {
            let mut f = Fixture::new(
                owner,
                0,
                &Services {
                    pbs_services,
                    mark_dirty,
                    ..SHARED
                },
                &VEHICLE,
            );
            f.leaves = Box::leak(Box::new(Leaves {
                physics: crash_physics(|_, _| {}),
                ..*f.leaves
            }));
            tables::load(f.train().vehicle(), 4);
            PBS.with(|p| {
                p.set(Box::leak(Box::new(crate::pbs::PbsServices {
                    shared: f.shared,
                    show_reservation: crate::test_tables::const_true0,
                    assertions: false,
                    ..crate::test_tables::PBS
                })));
            });
            // SAFETY: The fixture's map; no reference into it is live. `MP_RAILWAY` in the
            // type nibble, `RAIL_TILE_NORMAL` with `TRACK_BIT_X` in m5.
            unsafe {
                let tile = &mut *f.base.add(TILE.base() as usize);
                tile.r#type = crate::tile_type::TileType::MP_RAILWAY.to_underlying() << 4;
                tile.m5 = TrackBits::TRACK_BIT_X.to_underlying();
            }
            f.train().set_track(TrackBits::TRACK_BIT_X);
            take();
            MARKED.with(|m| m.borrow_mut().clear());
            let world = crate::map_func::World::new(f.shared);
            assert_eq!(f.game().train_crashed(f.train()), 4);
            assert_eq!(f.train().crash_anim_pos(), 1);
            // `new ScriptEventVehicleCrashed(v->index, v->tile, CRASH_TRAIN, victims,
            // v->owner)`, field by field.
            let crashed = ScriptEvent {
                r#type: ScriptEventType::ET_VEHICLE_CRASHED,
                vehicle: VEHICLE_ID.base(),
                other_vehicle: 0,
                tile: TILE.base(),
                // `CRASH_TRAIN`, pinned here: the body supplies `CrashReason::CRASH_TRAIN`.
                crash_reason: CrashReason::from_underlying(0),
                victims: 4,
                button: 0,
                station: 0,
                subsidy: 0,
                industry: 0,
                engine: 0,
                town: 0,
                unique_id: 0,
                page: 0,
                element: 0,
                company: owner.base(),
                other_company: 0,
                value: 0,
                text: std::ptr::null(),
                text_length: 0,
            };
            assert_eq!(
                MARKED.with(std::cell::RefCell::take),
                vec![(
                    TILE,
                    vec![
                        Effect::ScriptEventNew(crashed),
                        Effect::ScriptEventNew(crashed)
                    ]
                )]
            );
            assert_eq!(take(), Vec::new());
            assert_eq!(
                world.get_rail_reservation_track_bits(TILE),
                TrackBits::TRACK_BIT_X
            );

            // Already crashed: no events, no victims, and the track is reserved again.
            world.unreserve_track(TILE, Track::TRACK_X);
            f.train()
                .vehicle()
                .set_vehstatus(f.train().vehicle().vehstatus().set(VehState::Crashed));
            assert_eq!(f.game().train_crashed(f.train()), 0);
            assert_eq!(
                MARKED.with(std::cell::RefCell::take),
                vec![(TILE, Vec::new())]
            );
            assert_eq!(
                world.get_rail_reservation_track_bits(TILE),
                TrackBits::TRACK_BIT_X
            );
            assert_eq!(take(), Vec::new());
        }
    }

    /// `CheckTrainCollision(Train *v)` against the original body: both walks, the per-
    /// vehicle overload's crash order, the victim-count headline and the rating before the
    /// sound. Each case runs in an isolated child because the tile index is process-wide.
    mod collision {
        use super::*;
        use std::cell::RefCell;

        /// The reservation bits of `TUNNEL` and `OTHER_END` (`HasTunnelBridgeReservation`,
        /// `m5` bit 4), read from the fixture's map when a call is observed.
        type Reserved = (bool, bool);
        /// What the child observes, in call order.
        #[derive(Debug, PartialEq)]
        enum Call {
            /// `Vehicle::Crash` of the record, where it marks the part, with the wormhole reservations `TrainCrashed` has written before it.
            Crash(*mut crate::vehicle_base::VehicleRecord, Reserved),
            /// `ModifyStationRatingAround`'s lower rating, seen at the next call, with the
            /// reservations then.
            Rating(Reserved),
            /// `SndPlayVehicleFx(SND_13_TRAIN_COLLISION, v)`.
            Sound(*mut crate::vehicle_base::VehicleRecord, SoundID),
        }
        thread_local! {
            static CALLS: RefCell<Vec<Call>> = const { RefCell::new(Vec::new()) };
            static FAILED: Cell<u32> = const { Cell::new(0) };
            static MAP: Cell<Option<&'static Services>> = const { Cell::new(None) };
            /// The rated station, until its rating changed.
            static RATED: Cell<Option<*mut crate::base_station_base::BaseStation>> =
                const { Cell::new(None) };
        }
        /// The two tunnel ends' reservation bits in the fixture's map.
        fn reserved() -> Reserved {
            let world =
                crate::map_func::World::new(MAP.with(Cell::get).expect("the fixture's map"));
            let bit = |t: TileIndex| crate::map_func::World::byte(world.types.m5(t)) & 0x10 != 0;
            (bit(TUNNEL), bit(OTHER_END))
        }
        extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            FAILED.with(|f| f.set(f.get() + 1));
        }
        fn call(c: Call) {
            if let Some(st) = RATED.get()
                && crate::station_service::fixture::rating(st) != 200
            {
                // `-160`, pinned.
                assert_eq!(crate::station_service::fixture::rating(st), 40);
                RATED.set(None);
                call(Call::Rating(reserved()));
            }
            CALLS.with(|calls| calls.borrow_mut().push(c));
        }
        /// `Vehicle::Crash` marks each part it crashed; the fixture's parts are single.
        fn crashed(name: &str, v: VehicleRef) {
            assert_eq!(name, "mark_all_viewports_dirty");
            assert!(v.vehstatus().test(VehState::Crashed));
            call(Call::Crash(v.0.as_ptr().cast(), reserved()));
        }
        static TRUE: bool = true;
        extern "C" fn play_sound(v: VehicleRef, sound: u16) {
            call(Call::Sound(v.0.as_ptr().cast(), SoundID::from_base(sound)));
        }

        /// Tile (5, 5): plain rail with `TRACK_BIT_X`.
        const RAIL: TileIndex = TileIndex::from_base(5 + 5 * 16);
        /// Tile (8, 2), a rail tunnel entrance facing south-east, and its other end (8, 10).
        const TUNNEL: TileIndex = TileIndex::from_base(8 + 2 * 16);
        const OTHER_END: TileIndex = TileIndex::from_base(8 + 10 * 16);

        /// The fixture's train and the tables of the collision bodies.
        #[allow(unsafe_code, reason = "stores to the fixture's map")]
        fn fixture() -> Fixture {
            const COLLISION_SETTINGS: crate::settings_type::SettingAddresses =
                crate::settings_type::SettingAddresses {
                    disaster_sound: &raw const TRUE,
                    ..crate::settings_type::SettingAddresses::NULL
                };
            // The child holds the cargo registry to its end.
            std::mem::forget(tables::passengers_and_mail());
            crate::window_func::testing::take();
            let (station_pool, st) = crate::test_kit::TestStations::rated(STATION, RAIL, LOCAL);
            RATED.set(Some(st));
            let mut f = Fixture::new(
                LOCAL,
                0,
                &Services {
                    settings: std::ptr::from_ref(&COLLISION_SETTINGS),
                    pbs_services,
                    station_pool,
                    ..SHARED
                },
                &crate::vehicle::VehicleServices {
                    play_sound,
                    ..VEHICLE
                },
            );
            f.leaves = Box::leak(Box::new(Leaves {
                physics: crash_physics(crashed),
                ..*f.leaves
            }));
            PBS.with(|p| {
                p.set(Box::leak(Box::new(crate::pbs::PbsServices {
                    shared: f.shared,
                    show_reservation: hidden,
                    assertions: false,
                    ..crate::test_tables::PBS
                })));
            });
            // SAFETY: The fixture's map; no reference into it is live. `RAIL` is
            // `MP_RAILWAY`, `RAIL_TILE_NORMAL` with `TRACK_BIT_X`; both tunnel ends are
            // `MP_TUNNELBRIDGE` rail tunnels (m5 bit 7 clear, transport 0), facing
            // `DIAGDIR_SE` and `DIAGDIR_NW`.
            unsafe {
                let tile = |t: TileIndex| &mut *f.base.add(t.base() as usize);
                tile(RAIL).r#type = crate::tile_type::TileType::MP_RAILWAY.to_underlying() << 4;
                tile(RAIL).m5 = TrackBits::TRACK_BIT_X.to_underlying();
                for (t, dir) in [
                    (TUNNEL, DiagDirection::DIAGDIR_SE),
                    (OTHER_END, DiagDirection::DIAGDIR_NW),
                ] {
                    tile(t).r#type =
                        crate::tile_type::TileType::MP_TUNNELBRIDGE.to_underlying() << 4;
                    tile(t).m5 = dir.to_underlying();
                }
            }
            MAP.with(|m| m.set(Some(f.shared)));
            // SAFETY: The fixture's shared table; the child's station index is its own.
            unsafe { crate::station::spatial::openttd_rust_station_rebuild_index(f.shared) };
            f
        }

        /// A train part of the fixture's owner on `tile` at (`x`, `y`), eight units long,
        /// on `track`, inserted into the tile index.
        #[allow(unsafe_code, reason = "stores to the test's records")]
        fn part(
            f: &Fixture,
            record: *mut crate::vehicle_base::VehicleRecord,
            tile: TileIndex,
            x: i32,
            y: i32,
            track: TrackBits,
        ) -> Handle {
            // SAFETY: The test's live record and its owners.
            unsafe {
                if (*record).owner == CompanyID::INVALID_OWNER {
                    (*record).owner = LOCAL;
                    (*record).direction = crate::direction_type::Direction::DIR_NE;
                }
                (*record).tile = tile;
                (*record).x_pos = x;
                (*record).y_pos = y;
                (*(*record).ground).cache.cached_veh_length = 8;
            }
            let h = Handle::from_record(record.cast());
            h.set_track(track);
            tables::load(h.vehicle(), 4);
            crate::vehicle::occupancy::update_position(h.vehicle(), f.shared.map());
            h
        }
        fn new_part(f: &Fixture, tile: TileIndex, x: i32, y: i32, track: TrackBits) -> Handle {
            part(
                f,
                crate::vehicle_base::VehicleRecord::new(
                    std::ptr::null_mut(),
                    VehicleType::VEH_TRAIN,
                ),
                tile,
                x,
                y,
                track,
            )
        }
        /// `STR_NEWS_TRAIN_CRASH` with `victims`, `NewsType::Accident` and the tile.
        fn crash_news(victims: u64, tile: TileIndex) -> Effect {
            Effect::News {
                headline: encoded(STR_NEWS_TRAIN_CRASH.base(), &[Param::N(victims)]),
                r#type: NewsType::Accident,
                style: NewsStyle::Thin,
                flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
                ref1: NewsReference::Tile(tile),
                ref2: NewsReference::None,
                data: None,
                advice_type: AdviceType::Invalid,
            }
        }

        /// Outside a wormhole the body walks the vehicles near the train to the end. Each
        /// colliding train crashes `v` first (`TrainCrashed(t)`, then `TrainCrashed(coll)`),
        /// and the second collision finds `v` already crashed; a train beyond the walk's
        /// distance is not visited. 4 + 4 + 0 + 4 victims give the headline, then the
        /// rating change and then the sound.
        #[test]
        fn near_walk_crashes_each_colliding_train_and_reports_the_victims() {
            if crate::services_assert::isolate_test_check(
                "train::tests::bodies::collision::near_walk_crashes_each_colliding_train_and_reports_the_victims",
                record_failure,
            ) {
                return;
            }
            let f = fixture();
            let v = part(&f, f.record, RAIL, 88, 88, TrackBits::TRACK_BIT_X);
            let first = new_part(&f, RAIL, 90, 88, TrackBits::TRACK_BIT_X);
            let second = new_part(&f, RAIL, 88, 86, TrackBits::TRACK_BIT_X);
            let _far = new_part(
                &f,
                TileIndex::from_base(12 + 12 * 16),
                200,
                200,
                TrackBits::TRACK_BIT_X,
            );
            take();
            CALLS.with(|c| c.borrow_mut().clear());
            assert!(f.game().check_train_collision(v));
            let calls = CALLS.with(RefCell::take);
            let crashes: Vec<_> = calls
                .iter()
                .filter_map(|c| match c {
                    Call::Crash(r, _) => Some(*r),
                    _ => None,
                })
                .collect();
            assert_eq!(crashes.len(), 3, "{calls:?}");
            assert_eq!(crashes[0], v.record.cast());
            let mut victims_hit = crashes[1..].to_vec();
            victims_hit.sort();
            let mut expected = vec![first.record.cast(), second.record.cast()];
            expected.sort();
            assert_eq!(victims_hit, expected);
            assert_eq!(
                &calls[3..],
                [
                    Call::Rating((false, false)),
                    Call::Sound(
                        v.record.cast(),
                        // `SND_13_TRAIN_COLLISION`, pinned: the body converts the named sound.
                        SoundID::from_base(17)
                    )
                ]
            );
            let news: Vec<_> = take()
                .into_iter()
                .filter(|e| matches!(e, Effect::News { .. }))
                .collect();
            assert_eq!(news, vec![crash_news(12, RAIL)]);
            assert_eq!(FAILED.with(Cell::get), 0);
        }

        /// In a wormhole the body walks the vehicles on the train's tile and then those on
        /// the other end, each to the end: the train itself is skipped as its own wagon,
        /// the part on the entrance crashes before the one on the other end. Each
        /// `TrainCrashed` re-reserves its part's wormhole after the crash, so each later
        /// crash and the rating see the ends reserved so far. The second `TrainCrashed(v)`
        /// writes `TUNNEL`'s bit again, the same value: the map cannot show that write, and a
        /// source comparison with the original covers it.
        #[test]
        fn wormhole_walk_visits_the_tile_then_the_other_end() {
            if crate::services_assert::isolate_test_check(
                "train::tests::bodies::collision::wormhole_walk_visits_the_tile_then_the_other_end",
                record_failure,
            ) {
                return;
            }
            let f = fixture();
            let v = part(&f, f.record, TUNNEL, 136, 40, TrackBits::TRACK_BIT_WORMHOLE);
            let entrance = new_part(&f, TUNNEL, 138, 40, TrackBits::TRACK_BIT_WORMHOLE);
            let other = new_part(&f, OTHER_END, 136, 42, TrackBits::TRACK_BIT_WORMHOLE);
            take();
            CALLS.with(|c| c.borrow_mut().clear());
            assert!(f.game().check_train_collision(v));
            let calls = CALLS.with(RefCell::take);
            assert_eq!(
                calls,
                [
                    Call::Crash(v.record.cast(), (false, false)),
                    Call::Crash(entrance.record.cast(), (true, false)),
                    // The second collision: `TrainCrashed(v)` crashes nothing but
                    // re-reserves `v`'s wormhole.
                    Call::Crash(other.record.cast(), (true, false)),
                    Call::Rating((true, true)),
                    Call::Sound(
                        v.record.cast(),
                        // `SND_13_TRAIN_COLLISION`, pinned: the body converts the named sound.
                        SoundID::from_base(17)
                    ),
                ]
            );
            let news: Vec<_> = take()
                .into_iter()
                .filter(|e| matches!(e, Effect::News { .. }))
                .collect();
            assert_eq!(news, vec![crash_news(12, TUNNEL)]);
            assert_eq!(FAILED.with(Cell::get), 0);
        }
    }

    /// `CmdReverseTrainDirection` and `CmdForceTrainProceed` through their argument structs,
    /// with recording cost, ownership and window tables. Each expectation is read from the
    /// original command.
    mod commands {
        use super::*;
        use crate::table::strings::STR_ERROR_OWNED_BY;
        use crate::window_func::testing::Effect as Window;
        use std::cell::RefCell;

        /// One cost operation on the command's result, in call order.
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Cost {
            /// `CommandCost(msg)`, or `CMD_ERROR` with `INVALID_STRING_ID`.
            Error(StringID),
            /// A successful zero cost.
            Zero,
            /// `CheckOwnership`'s owner and tile parameters for its error message.
            OwnedBy(Owner, TileIndex),
            /// `CheckOwnership`'s error owner.
            ErrorOwner(Owner),
        }
        /// `CMD_ERROR`: `INVALID_STRING_ID`, pinned, as `cmd_error` passes the named constant.
        const CMD_ERROR: Cost = Cost::Error(StringID::from_base(0xFFFF));
        thread_local! {
            static COSTS: RefCell<Vec<Cost>> = const { RefCell::new(Vec::new()) };
            static FAILED: Cell<bool> = const { Cell::new(false) };
            static TRAIN: Cell<*mut crate::vehicle_base::VehicleRecord> =
                const { Cell::new(std::ptr::null_mut()) };
        }
        fn cost(c: Cost) {
            COSTS.with(|costs| costs.borrow_mut().push(c));
        }
        extern "C" fn error(_: *mut crate::services::CommandCost, msg: u32) {
            FAILED.set(true);
            cost(Cost::Error(StringID::from_base(msg)));
        }
        extern "C" fn zero(_: *mut crate::services::CommandCost) {
            FAILED.set(false);
            cost(Cost::Zero);
        }
        extern "C" fn success(_: *const crate::services::CommandCost) -> bool {
            !FAILED.get()
        }
        extern "C" fn encode_owned_by(
            _: *mut crate::services::CommandCost,
            owner: Owner,
            tile: TileIndex,
        ) {
            cost(Cost::OwnedBy(owner, tile));
        }
        extern "C" fn error_owner(_: *mut crate::services::CommandCost, owner: Owner) {
            cost(Cost::ErrorOwner(owner));
        }
        extern "C" fn current_company() -> u8 {
            LOCAL.base()
        }
        /// The fixture's train, `AM_REALISTIC`, and the command tables over it.
        struct Command {
            f: Fixture,
            common: &'static crate::vehicle_transactions::CommonServices,
        }
        impl Command {
            #[allow(unsafe_code, reason = "stores the consist to the fixture's record")]
            fn new(owner: Owner, subtype: u8) -> Self {
                static MODEL: u8 =
                    crate::vehicle_type::AccelerationModel::AM_REALISTIC.to_underlying();
                let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
                    train_acceleration_model: &raw const MODEL,
                    ..crate::settings_type::SettingAddresses::NULL
                }));
                let mut f = Fixture::new(
                    owner,
                    subtype,
                    &Services {
                        settings,
                        local_company,
                        ..SHARED
                    },
                    &crate::vehicle::VehicleServices {
                        engine_pool: crate::test_kit::TestEngines::one(
                            crate::engine_type::EngineID::from_base(0),
                            Box::leak(Box::default()),
                        ),
                        ..VEHICLE
                    },
                );
                // `GroundVehicle::IsChainInDepot` reads the map through the ground table.
                let mut capabilities = crate::engine_capabilities::TEST_TABLE;
                capabilities.shared = f.shared;
                f.leaves = Box::leak(Box::new(Leaves {
                    physics: Box::leak(Box::new(crate::ground_vehicle::Services {
                        capabilities: Box::leak(Box::new(capabilities)),
                        ..GROUND_VEHICLE
                    })),
                    ..*f.leaves
                }));
                VehicleRef::of(f.record)
                    .set_engine_type(crate::engine_type::EngineID::from_base(0));
                TRAIN.set(f.record);
                // SAFETY: The fixture's record; `ResetDepotUnbunching` writes its consist.
                unsafe {
                    let consist = (*f.record).consist;
                    (*consist).depot_unbunching_last_departure = 1;
                    (*consist).depot_unbunching_next_departure = 2;
                    (*consist).round_trip_time = 3;
                }
                let costs = Box::leak(Box::new(crate::services::CommandCostServices {
                    encode_owned_by,
                    error,
                    error_owner,
                    success,
                    zero,
                    ..crate::test_tables::COMMAND_COSTS
                }));
                let company: &'static crate::company::Services =
                    Box::leak(Box::new(crate::company::Services {
                        finance: Box::leak(Box::new(crate::company::FinanceServices {
                            ..crate::test_tables::FINANCE
                        })),
                        shared: Box::leak(Box::new(crate::services::Services {
                            current_company,
                            ..*f.shared
                        })),
                        cost: costs,
                        ..crate::test_tables::COMPANY
                    }));
                COMPANY.with(|c| c.set(company));
                // The vehicle pool: the fixture's train at its index, and no other vehicle.
                let pool = Box::leak(Box::new(crate::test_kit::TestPool::<
                    VehicleID,
                    crate::vehicle_base::VehicleRecord,
                    std::ffi::c_void,
                >::new(32)));
                pool.insert(
                    crate::pool::PoolId::index(VEHICLE_ID),
                    f.record.cast(),
                    f.record,
                );
                let orders = Box::leak(Box::new(crate::orders::Leaves {
                    scheduler: Box::leak(Box::new(crate::vehicle::scheduler::SchedulerServices {
                        pool: pool.descriptor_slot(),
                        ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
                    })),
                    ..crate::test_tables::ORDERS
                }));
                let common = Box::leak(Box::new(crate::vehicle_transactions::CommonServices {
                    base: Box::leak(Box::new(crate::vehicle_transactions::TransactionServices {
                        commands: Box::leak(Box::new(crate::services::CommandServices {
                            company: company_table,
                            cost: costs,
                            ..crate::test_tables::COMMANDS
                        })),
                        cost: costs,
                        ..crate::test_tables::VEHICLE_TRANSACTION
                    })),
                    orders,
                    ..crate::test_tables::VEHICLE_COMMON
                }));
                COSTS.with(|c| c.borrow_mut().clear());
                FAILED.set(false);
                crate::window_func::testing::take();
                Self { f, common }
            }
            fn context(&self, flags: DoCommandFlags) -> CommandContext<'static> {
                CommandContext {
                    common: self.common,
                    out: std::ptr::dangling_mut(),
                    flags,
                }
            }
            fn reverse(
                &self,
                veh_id: VehicleID,
                reverse_single_veh: bool,
                flags: DoCommandFlags,
            ) -> Vec<Cost> {
                self.f.game().cmd_reverse_train_direction(
                    &self.context(flags),
                    CmdReverseTrainDirection {
                        veh_id,
                        reverse_single_veh,
                    },
                );
                COSTS.with(RefCell::take)
            }
            fn force(&self, veh_id: VehicleID, flags: DoCommandFlags) -> Vec<Cost> {
                self.f
                    .game()
                    .cmd_force_train_proceed(&self.context(flags), CmdForceTrainProceed { veh_id });
                COSTS.with(RefCell::take)
            }
            fn train(&self) -> Handle {
                self.f.train()
            }
            /// Make the fixture's tile a rail depot and its train stand in it.
            #[allow(unsafe_code, reason = "stores to the fixture's map")]
            fn in_depot(&self) {
                // SAFETY: The fixture's map; no reference into it is live. `MP_RAILWAY` with
                // `RAIL_TILE_DEPOT` in m5 bits 6..7.
                unsafe {
                    let tile = &mut *self.f.base.add(TILE.base() as usize);
                    tile.r#type = crate::tile_type::TileType::MP_RAILWAY.to_underlying() << 4;
                    tile.m5 = crate::rail_map::RailTileType::Depot.to_underlying() << 6;
                }
                self.train().set_track(TrackBits::TRACK_BIT_DEPOT);
                self.train().vehicle().set_cur_speed(0);
            }
            #[allow(unsafe_code, reason = "reads the fixture's consist")]
            fn consist(&self) -> (u64, u64, i32) {
                // SAFETY: The consist this fixture set.
                unsafe {
                    let c = &*(*self.f.record).consist;
                    (
                        c.depot_unbunching_last_departure,
                        c.depot_unbunching_next_departure,
                        c.round_trip_time,
                    )
                }
            }
        }
        thread_local! {
            static COMPANY: Cell<*const crate::company::Services> = const { Cell::new(std::ptr::null()) };
        }
        extern "C" fn company_table() -> *const crate::company::Services {
            COMPANY.with(Cell::get)
        }
        /// The executed command's flags.
        fn execute() -> DoCommandFlags {
            DoCommandFlags::from_element(DoCommandFlag::Execute)
        }
        /// A wagon's subtype: `SetWagon`, which has no port, is `SetBit(subtype, GVSF_WAGON)`.
        fn wagon() -> u8 {
            let mut subtype = 0;
            crate::bitmath_func::set_bit8(
                &mut subtype,
                crate::vehicle_base::GroundVehicleSubtypeFlags::GVSF_WAGON.to_underlying(),
            )
        }

        /// `if (v == nullptr) return CMD_ERROR;` then `CheckOwnership(v->owner)`: another
        /// company's train fails with `STR_ERROR_OWNED_BY`, whose owner and tile parameters
        /// the local company's command adds. Both commands share these results; force
        /// proceed tests `IsPrimaryVehicle` first, so another company's wagon gets
        /// `CMD_ERROR` and no ownership check.
        #[test]
        fn lookup_and_ownership_fail_in_the_original_order() {
            let c = Command::new(LOCAL, front_engine());
            assert_eq!(
                c.reverse(
                    VehicleID::from_base(VEHICLE_ID.base() + 1),
                    false,
                    execute()
                ),
                [CMD_ERROR]
            );
            assert_eq!(
                c.force(VehicleID::from_base(VEHICLE_ID.base() + 1), execute()),
                [CMD_ERROR]
            );

            // The original's string ID, pinned: the ownership check passes the named constant.
            assert_eq!(STR_ERROR_OWNED_BY, StringID::from_base(0xF61));
            let other = CompanyID::from_base(LOCAL.base() + 1);
            let owned_by = [
                Cost::Error(STR_ERROR_OWNED_BY),
                Cost::OwnedBy(other, TileIndex::from_base(0)),
                Cost::ErrorOwner(other),
            ];
            let c = Command::new(other, front_engine());
            assert_eq!(c.reverse(VEHICLE_ID, false, execute()), owned_by);
            assert_eq!(c.reverse(VEHICLE_ID, true, execute()), owned_by);
            assert_eq!(c.force(VEHICLE_ID, execute()), owned_by);
            let c = Command::new(other, wagon());
            assert_eq!(c.force(VEHICLE_ID, execute()), [CMD_ERROR]);
            assert_eq!(crate::window_func::testing::take(), []);
        }

        /// The whole-train branch alone tests `IsFrontEngine`, crashed and broken down for
        /// `CMD_ERROR`. A query succeeds without a change; the executed command cancels
        /// `force_proceed`, dirties the vehicle view, and under `AM_REALISTIC` with the train
        /// moving flips `Reversing`, then resets the unbunching data.
        #[test]
        fn reverse_whole_train_checks_the_front_engine_and_changes_state_only_on_execute() {
            let c = Command::new(LOCAL, wagon());
            assert_eq!(
                c.reverse(VEHICLE_ID, false, execute()),
                [Cost::Zero, CMD_ERROR]
            );
            for broken in [false, true] {
                let c = Command::new(LOCAL, front_engine());
                if broken {
                    c.train().vehicle().set_breakdown_ctr(1);
                } else {
                    c.train()
                        .vehicle()
                        .set_vehstatus(c.train().vehicle().vehstatus().set(VehState::Crashed));
                }
                assert_eq!(
                    c.reverse(VEHICLE_ID, false, execute()),
                    [Cost::Zero, CMD_ERROR]
                );
            }

            let c = Command::new(LOCAL, front_engine());
            c.train()
                .set_force_proceed(TrainForceProceeding::TFP_SIGNAL);
            c.train().vehicle().set_cur_speed(10);
            assert_eq!(
                c.reverse(VEHICLE_ID, false, DoCommandFlags::EMPTY),
                [Cost::Zero]
            );
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_SIGNAL);
            assert!(!c.train().flags().test(VehicleRailFlag::Reversing));
            assert_eq!(c.consist(), (1, 2, 3));
            assert_eq!(crate::window_func::testing::take(), []);

            assert_eq!(c.reverse(VEHICLE_ID, false, execute()), [Cost::Zero]);
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_NONE);
            assert!(c.train().flags().test(VehicleRailFlag::Reversing));
            assert_eq!(c.consist(), (0, 0, 0));
            assert_eq!(
                crate::window_func::testing::take(),
                [Window::SetWindowDirty(
                    WindowClass::WC_VEHICLE_VIEW,
                    WindowNumber::from_base(VEHICLE_ID.base() as i32)
                )]
            );
        }

        /// The single-unit branch: a multiheaded unit gets
        /// `STR_ERROR_CAN_T_REVERSE_DIRECTION_RAIL_VEHICLE_MULTIPLE_UNITS`; a front engine
        /// that is not stopped in its depot gets
        /// `STR_ERROR_TRAINS_CAN_ONLY_BE_ALTERED_INSIDE_A_DEPOT`, and so does a stopped
        /// one outside a depot. A free wagon has no stopped state, so in its depot it
        /// passes `IsStoppedInDepot`; the whole-train checks do not apply to it, and the
        /// query succeeds without a change.
        #[test]
        fn reverse_single_unit_returns_the_two_strings_and_passes_a_free_wagon_in_its_depot() {
            // The original's string IDs, pinned: the body passes the named constants.
            assert_eq!(
                STR_ERROR_CAN_T_REVERSE_DIRECTION_RAIL_VEHICLE_MULTIPLE_UNITS,
                StringID::from_base(0xFE1)
            );
            assert_eq!(
                STR_ERROR_TRAINS_CAN_ONLY_BE_ALTERED_INSIDE_A_DEPOT,
                StringID::from_base(0xFDE)
            );
            let c = Command::new(
                LOCAL,
                crate::ground_vehicle::set_multiheaded(front_engine()),
            );
            assert_eq!(
                c.reverse(VEHICLE_ID, true, execute()),
                [
                    Cost::Zero,
                    Cost::Error(STR_ERROR_CAN_T_REVERSE_DIRECTION_RAIL_VEHICLE_MULTIPLE_UNITS)
                ]
            );
            let depot = [
                Cost::Zero,
                Cost::Error(STR_ERROR_TRAINS_CAN_ONLY_BE_ALTERED_INSIDE_A_DEPOT),
            ];
            let c = Command::new(LOCAL, front_engine());
            c.in_depot();
            assert_eq!(c.reverse(VEHICLE_ID, true, execute()), depot);
            let c = Command::new(LOCAL, front_engine());
            c.train()
                .vehicle()
                .set_vehstatus(c.train().vehicle().vehstatus().set(VehState::Stopped));
            assert_eq!(c.reverse(VEHICLE_ID, true, execute()), depot);
            // Stopped in its depot: the query succeeds without a change.
            let c = Command::new(LOCAL, front_engine());
            c.in_depot();
            c.train()
                .vehicle()
                .set_vehstatus(c.train().vehicle().vehstatus().set(VehState::Stopped));
            assert_eq!(
                c.reverse(VEHICLE_ID, true, DoCommandFlags::EMPTY),
                [Cost::Zero]
            );
            assert!(!c.train().flags().test(VehicleRailFlag::Flipped));

            let c = Command::new(LOCAL, crate::ground_vehicle::set_free_wagon(0));
            c.in_depot();
            c.train()
                .vehicle()
                .set_vehstatus(c.train().vehicle().vehstatus().set(VehState::Crashed));
            assert_eq!(
                c.reverse(VEHICLE_ID, true, DoCommandFlags::EMPTY),
                [Cost::Zero]
            );
            assert!(!c.train().flags().test(VehicleRailFlag::Flipped));
            assert_eq!(crate::window_func::testing::take(), []);
        }

        /// `DetermineNextTrainForceProceeding`: a running train is forced to the signal, a
        /// train in its depot is marked stuck, a stuck train before a tile without signals
        /// stays stuck, and a train already passing a signal is cancelled. Only the
        /// executed command stores it, dirties the view and resets the unbunching data.
        #[test]
        fn force_proceed_stores_the_next_force_proceeding_only_on_execute() {
            let c = Command::new(LOCAL, front_engine());
            c.train().set_track(TrackBits::TRACK_BIT_X);
            assert_eq!(c.force(VEHICLE_ID, DoCommandFlags::EMPTY), [Cost::Zero]);
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_NONE);
            assert_eq!(c.consist(), (1, 2, 3));
            assert_eq!(crate::window_func::testing::take(), []);
            assert_eq!(c.force(VEHICLE_ID, execute()), [Cost::Zero]);
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_SIGNAL);
            assert_eq!(c.consist(), (0, 0, 0));
            assert_eq!(
                crate::window_func::testing::take(),
                [Window::SetWindowDirty(
                    WindowClass::WC_VEHICLE_VIEW,
                    WindowNumber::from_base(VEHICLE_ID.base() as i32)
                )]
            );
            // Passing a signal already: the order is cancelled.
            assert_eq!(c.force(VEHICLE_ID, execute()), [Cost::Zero]);
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_NONE);

            let c = Command::new(LOCAL, front_engine());
            c.in_depot();
            assert_eq!(c.force(VEHICLE_ID, execute()), [Cost::Zero]);
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_STUCK);

            let c = Command::new(LOCAL, front_engine());
            c.train().set_track(TrackBits::TRACK_BIT_X);
            c.train()
                .set_flags(c.train().flags().set(VehicleRailFlag::Stuck));
            assert_eq!(c.force(VEHICLE_ID, execute()), [Cost::Zero]);
            assert_eq!(c.train().force_proceed(), TrainForceProceeding::TFP_STUCK);
        }
        thread_local! {
            static HEAD_FAILED: Cell<u32> = const { Cell::new(0) };
        }
        extern "C" fn record_head_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            HEAD_FAILED.with(|f| f.set(f.get() + 1));
        }
        /// `Vehicle::IsStoppedInDepot` asserts `this == this->First()`: the second part of
        /// a chain fails it once, and the head passes it.
        #[test]
        #[allow(
            unsafe_code,
            reason = "links the test's second record behind the fixture's"
        )]
        fn is_stopped_in_depot_asserts_the_head_of_the_chain() {
            if crate::services_assert::isolate_test_check(
                "train::tests::bodies::commands::is_stopped_in_depot_asserts_the_head_of_the_chain",
                record_head_failure,
            ) {
                return;
            }
            let c = Command::new(LOCAL, front_engine());
            let second = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                VehicleType::VEH_TRAIN,
            );
            // SAFETY: The fresh record and the fixture's head, linked as `Next()`.
            unsafe {
                (*second).first = c.f.record;
                (*second).tile = TILE;
                (*c.f.record).next = second;
            }
            let head = c.train().vehicle();
            assert!(!crate::vehicle_base::is_stopped_in_depot(
                head,
                c.f.leaves.physics
            ));
            assert_eq!(HEAD_FAILED.with(Cell::get), 0);
            let _ = crate::vehicle_base::is_stopped_in_depot(
                VehicleRef::of(second),
                c.f.leaves.physics,
            );
            assert_eq!(HEAD_FAILED.with(Cell::get), 1);
        }
    }
}

/// `CheckTrainsLengths` over the trains no scenario breaks.
mod lengths {
    use super::super::*;
    use crate::command_type::{
        CommandFlag, CommandFlags, CommandPauseLevel, CommandType, Commands,
    };
    use crate::news_func::testing::{Effect, Param, encoded, error_message, take};
    use crate::openttd::PauseModes;
    use crate::services::CommandServices;
    use crate::test_kit::leak;
    use crate::test_tables as tt;
    use crate::vehicle::lifecycle::tests::tables;
    use crate::vehicle_base::{VehStates, VehicleRecord};
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicU32, Ordering};

    const OWNER: CompanyID = CompanyID::from_base(2);
    /// A rail depot that faces north-east.
    const DEPOT: TileIndex = TileIndex::from_base(100);
    const TRACK: TrackBits = TrackBits::TRACK_BIT_X;
    const IN_DEPOT: TrackBits = TrackBits::TRACK_BIT_DEPOT;

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static VEHICLES: RefCell<Vec<VehicleRef>> = const { RefCell::new(Vec::new()) };
        static NETWORKING: Cell<bool> = const { Cell::new(false) };
        static SHARED: Cell<*const Services> = const { Cell::new(std::ptr::null()) };
        static CURRENT_COMPANY: Cell<u8> = const { Cell::new(OWNER.base()) };
        /// The executions of `CMD_PAUSE`.
        static PAUSES: Cell<u32> = const { Cell::new(0) };
    }
    /// Failed native assertions seen by the isolated child.
    static FAILED: AtomicU32 = AtomicU32::new(0);
    extern "C" fn record_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }

    extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
        VEHICLES.with_borrow(|all| all.iter().copied().find(|v| v.index().base() >= from))
    }
    #[expect(unsafe_code, reason = "the leaked table bound for this thread")]
    fn shared() -> &'static Services {
        // SAFETY: Bound and leaked by the test.
        unsafe { &*SHARED.get() }
    }
    extern "C" fn networking() -> bool {
        NETWORKING.get()
    }
    extern "C" fn current_company() -> u8 {
        CURRENT_COMPANY.get()
    }
    extern "C" fn set_current_company(company: u8) {
        CURRENT_COMPANY.set(company);
    }
    extern "C" fn finance() -> &'static crate::company::FinanceServices {
        leak(crate::company::FinanceServices {
            networking,
            pool: crate::test_kit::no_company_pool(),
            set_current_company,
            ..tt::FINANCE
        })
    }
    extern "C" fn company() -> *const crate::company::Services {
        leak(crate::company::Services {
            finance: finance(),
            network_server: tt::const_false0,
            ..tt::COMPANY
        })
    }
    /// `CMD_PAUSE`'s traits (`misc_cmd.h`): `{Server, NoEst}`, `ServerSetting`.
    extern "C" fn command_flags(cmd: u8) -> u16 {
        assert_eq!(cmd, Commands::CMD_PAUSE.to_underlying());
        CommandFlags::from_element(CommandFlag::Server)
            .with(CommandFlags::from_element(CommandFlag::NoEst))
            .base()
    }
    extern "C" fn command_type(_: u8) -> u8 {
        CommandType::ServerSetting.to_underlying()
    }
    extern "C" fn command() -> &'static CommandServices {
        leak(CommandServices {
            command_flags,
            command_type,
            command_valid: tt::const_true1,
            company,
            cost: &crate::test_kit::FAKE_COMMAND_COSTS,
            finance: finance(),
            shared: shared(),
            shift_pressed: tt::const_false0,
            signals: leak(crate::signal::SignalServices { ..tt::SIGNALS }),
            ..tt::COMMANDS
        })
    }
    extern "C" fn world() -> *const crate::genworld::WorldServices {
        leak(crate::genworld::WorldServices {
            modal: tt::const_true0,
            ..tt::WORLD
        })
    }
    extern "C" fn frame_begin(
        storage: *mut crate::session::FrameStorage,
    ) -> *mut crate::session::Frame {
        storage.cast()
    }
    extern "C" fn frame_end(_: *mut crate::session::Frame, _: *mut crate::session::Frame) -> bool {
        true
    }
    extern "C" fn pause_change(_: u8, mode: PauseMode) {
        assert_eq!(mode, PauseMode::Error);
        PAUSES.set(PAUSES.get() + 1);
    }
    extern "C" fn session() -> &'static crate::session::Services {
        leak(crate::session::Services {
            company: leak(crate::company::Services {
                finance: finance(),
                network_server: tt::const_false0,
                ..tt::COMPANY
            }),
            pause_change,
            scripts_enabled: tt::const_false0,
            shared: shared(),
            state_frame_begin: frame_begin,
            state_frame_end: frame_end,
            world,
            ..tt::SESSION
        })
    }
    extern "C" fn command_post() -> &'static crate::command_post::Services {
        leak(crate::command_post::Services {
            command,
            session,
            ..tt::COMMAND_POST
        })
    }

    /// A train of parts 8 units long from `index` on, each at its x position and on its track.
    fn train(index: u32, parts: &[(i32, TrackBits)]) -> VehicleRef {
        let parts: Vec<_> = (index..)
            .zip(parts)
            .map(|(index, &(x_pos, track))| {
                let v = VehicleRef::of(VehicleRecord::new(
                    std::ptr::null_mut(),
                    VehicleType::VEH_TRAIN,
                ));
                tables::set_index(v, VehicleID::from_base(index));
                v.set_owner(OWNER);
                v.set_tile(DEPOT);
                v.set_xy(x_pos, 100);
                v.gcache().set_cached_veh_length(8);
                Handle::from_vehicle(v).set_track(track);
                v
            })
            .collect();
        for pair in parts.windows(2) {
            tables::link(pair[0], pair[1]);
        }
        VEHICLES.with_borrow_mut(|all| all.extend(&parts));
        parts[0]
    }

    /// One critical message names each broken train once, and the first of them pauses the game,
    /// except in a network game. A train is broken where two parts on the track are not one
    /// vehicle offset apart, or where a part in a depot should have left it. Crashed trains and
    /// parts in the depot are not checked.
    #[test]
    fn each_broken_train_is_reported_once_and_the_game_pauses_once() {
        static PAUSE_LEVEL: u8 = CommandPauseLevel::NoActions.to_underlying();
        if crate::services_assert::isolate_test_check(
            "train::tests::lengths::each_broken_train_is_reported_once_and_the_game_pauses_once",
            record_failure,
        ) {
            return;
        }
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        map.set_tile_type(DEPOT, TileType::MP_RAILWAY);
        map.set_m5(DEPOT, 0xC0); // `RailTileType::Depot`, `DIAGDIR_NE`
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            ..tt::MOVEMENT
        }));
        SHARED.set(leak(Services {
            command_post,
            current_company,
            map: crate::map_func::fixture::statics(),
            movement: &raw const *movement,
            settings: leak(crate::settings_type::SettingAddresses {
                command_pause_level: &raw const PAUSE_LEVEL,
                ..crate::settings_type::SettingAddresses::NULL
            }),
            vehicle_next,
            ..tt::SHARED
        }));
        movement.shared = shared();
        let vs = tables::vehicles(&tables::Parts::new(shared(), |_, _| {}));

        train(0, &[(300, TRACK), (292, TRACK), (284, TRACK)]);
        train(10, &[(300, TRACK), (293, TRACK), (284, TRACK)]); // Two broken pairs.
        let crashed = train(20, &[(300, TRACK), (293, TRACK)]);
        crashed.set_vehstatus(VehStates::from_element(VehState::Crashed));
        // The next part leaves this depot where the first is at 1 in the tile (10 - 9).
        train(30, &[(16 * 16 + 1, TRACK), (0, IN_DEPOT)]);
        train(40, &[(16 * 16 + 2, TRACK), (0, IN_DEPOT)]);
        train(50, &[(300, IN_DEPOT), (0, IN_DEPOT)]);

        let message = |index: u64| -> Effect {
            error_message(
                encoded(
                    STR_BROKEN_VEHICLE_LENGTH.base(),
                    &[Param::N(index), Param::N(u64::from(OWNER.base()))],
                ),
                Vec::new(),
                3, // `WL_CRITICAL`
            )
        };
        let messages = || -> Vec<Effect> {
            take()
                .into_iter()
                .filter(|effect| matches!(effect, Effect::ShowErrorMessage { .. }))
                .collect()
        };
        crate::session::set_pause_mode(PauseModes::default());
        // Bind the recording tables of the windows and the news.
        crate::window_func::testing::take();
        take();

        NETWORKING.set(true);
        openttd_rust_check_trains_lengths(vs);
        assert_eq!(messages(), [message(10), message(30)]);
        assert_eq!(
            (PAUSES.get(), crate::session::pause_mode().any()),
            (0, false)
        );

        NETWORKING.set(false);
        openttd_rust_check_trains_lengths(vs);
        assert_eq!(messages(), [message(10), message(30)]);
        assert_eq!(PAUSES.get(), 1);
        assert!(crate::session::pause_mode().test(PauseMode::Error));
        assert_eq!(FAILED.load(Ordering::Relaxed), 0);
    }
}
