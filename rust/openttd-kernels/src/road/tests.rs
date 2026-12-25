/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The road vehicle movement and stop tables against the original's. The oracle is
//! transcribed from `OpenTTD` 15.3 (14ec60f248547d4d062a1160f0fc26d742319888),
//! `table/roadveh_movement.h`.
//! Each line is tram, state, then every original (x, y) byte pair in frame order.
//! It covers the tram/articulated table gap without claiming controller coverage.
#![deny(unsafe_code)]

#[test]
fn original_movement_and_stop_tables() {
    for line in include_str!("tests/movement-oracle.txt").lines() {
        let mut columns = line.split_whitespace();
        let tram = columns.next().unwrap() == "1";
        let state = columns.next().unwrap().parse::<usize>().unwrap();
        let row = columns.next().unwrap();
        for frame in 0..row.len() / 4 {
            let start = frame * 4;
            let x = u8::from_str_radix(&row[start..start + 2], 16).unwrap();
            let y = u8::from_str_radix(&row[start + 2..start + 4], 16).unwrap();
            assert_eq!(
                super::Game::road_drive_entry(
                    crate::road_type::RoadTramType::from_underlying(tram),
                    state,
                    frame
                ),
                super::RoadDriveEntry { x, y },
                "tram={tram}, state={state}, frame={frame}"
            );
        }
    }
    let stop_frames = [
        20, 20, 16, 16, 20, 20, 16, 16, 19, 19, 15, 15, 19, 19, 15, 15, 16, 16, 12, 12, 16, 16, 12,
        12, 15, 15, 11, 11, 15, 15, 11, 11,
    ];
    assert_eq!(crate::road_data::_ROAD_STOP_STOP_FRAME, stop_frames);
}

/// The two reversal switches of `IndividualRoadVehicleController`, every valid input
/// against the original's case table (`roadveh_cmd.cpp:1237-1242` and `:1380-1385`),
/// written out as the original's enum values.
#[test]
fn tram_reversal_switches() {
    use super::{tram_long_corner_trackdir, tram_turn_around_needed};
    use crate::road_type::RoadBits;
    use crate::track_type::Trackdir;
    /* TRACKDIR_RVREV_NE = 6, _SE = 7, _SW = 14, _NW = 15; ROAD_NW = 1, _SW = 2,
     * _SE = 4, _NE = 8. */
    for (dir, needed) in [(6, 2), (7, 1), (14, 8), (15, 4)] {
        assert_eq!(
            tram_turn_around_needed(Trackdir::from_underlying(dir)),
            RoadBits::from_underlying(needed),
            "trackdir {dir}"
        );
    }
    /* DIAGDIR_NE = 0, _SE = 1, _SW = 2, _NW = 3; the upper drive data bits are ignored. */
    for (x, dir) in [(3, 7), (0, 14), (1, 15), (2, 6)] {
        for high in [0, 0xFC] {
            assert_eq!(
                tram_long_corner_trackdir(x | high),
                Trackdir::from_underlying(dir),
                "x {x:#x}"
            );
        }
    }
}

/// The controller bodies against `src/roadveh_cmd.cpp`, through recording tables.
#[cfg(test)]
mod controller {
    use super::super::*;
    use crate::cargo_payment::CARGO_PAYMENT_POOL;
    use crate::company_type::CompanyID;
    use crate::news_func::testing::{Effect, Param, encoded, take};
    use crate::news_type::{AdviceType, NewsFlag, NewsFlags, NewsReference, NewsStyle};
    use crate::roadstop_base::{ROADSTOP_POOL, RoadStop, RoadStopStatusFlags};
    use crate::script_event::ScriptEventType;
    use crate::test_tables::{GROUND_VEHICLE, ROAD_LEAVES, SHARED, VEHICLE};
    use crate::vehicle::lifecycle::tests::tables;
    use std::cell::Cell;

    thread_local! {
        static BUS: Cell<bool> = const { Cell::new(true) };
        static ROADTYPE: Cell<RoadType> = const { Cell::new(RoadType::ROADTYPE_ROAD) };
        /// The arrival's station, and its `had_vehicle_of_type` at the first news effect.
        static ARRIVAL: Cell<*mut BaseStation> = const { Cell::new(std::ptr::null_mut()) };
        static HAD_AT_NEWS: Cell<Option<StationHadVehicleOfType>> = const { Cell::new(None) };
        static VICTIMS: Cell<u32> = const { Cell::new(0) };
        /// The station whose rating a crash lowers.
        static RATED_STATION: Cell<*mut BaseStation> = const { Cell::new(std::ptr::null_mut()) };
        /// The explosions a crash played.
        static EXPLOSIONS: Cell<u32> = const { Cell::new(0) };
    }
    const VEHICLE_ID: VehicleID = VehicleID::from_base(17);
    const STATION: StationID = StationID::from_base(55);
    /// The arrival's station, in a leaked pool of its own.
    fn station() -> (*const *const crate::pool::PoolDescriptor, StationHandle) {
        let (pool, st) = crate::test_kit::TestStations::one(STATION, |_| ());
        (pool, StationHandle { st })
    }
    const LOCAL: CompanyID = CompanyID::from_base(3);
    const TILE: TileIndex = TileIndex::from_base(100);
    const RAIL_TILE: TileIndex = TileIndex::from_base(200);
    /// `new ScriptEventStationFirstVehicle(st->index, v->index)`, field by field,
    /// independent of its constructor.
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
    const BUS_CARGO: u8 = 0;
    const TRUCK_CARGO: u8 = 1;
    /// The default road type table's classification, `ROADTYPE_ROAD` a road type and
    /// `ROADTYPE_TRAM` a tram type, held under the game-state test lock until dropped,
    /// which restores the previous masks. Of the fixture's cargoes, [`BUS_CARGO`] is passengers
    /// and [`TRUCK_CARGO`] is mail.
    struct DefaultRoadTypes {
        _masks: crate::type_registry::DefaultRoadTypeMasks,
        _registry: crate::cargo_registry::TestCargoRegistry,
        _guard: std::sync::MutexGuard<'static, ()>,
    }
    impl DefaultRoadTypes {
        fn new() -> Self {
            let guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
            let cargo = |class| crate::cargotype::CargoSpec {
                classes: crate::cargotype::CargoClasses::from_element(class),
                ..crate::cargotype::CargoSpec::DEFAULT
            };
            Self {
                _masks: crate::type_registry::DefaultRoadTypeMasks::new(),
                _registry: crate::cargo_registry::TestCargoRegistry::new()
                    .spec(BUS_CARGO, cargo(crate::cargotype::CargoClass::Passengers))
                    .spec(TRUCK_CARGO, cargo(crate::cargotype::CargoClass::Mail)),
                _guard: guard,
            }
        }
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
    /// Record the arrival's station bits at the first effect after the last reset: the bit is
    /// stored before any news or event.
    fn first_effect(_: &Effect) {
        if HAD_AT_NEWS.get().is_none() {
            HAD_AT_NEWS.set(Some(base_station_base::had_vehicle_of_type(ARRIVAL.get())));
        }
    }

    /// A road vehicle record of `owner`, its road owner and the tables of one entry.
    struct Fixture {
        record: *mut crate::vehicle_base::VehicleRecord,
        leaves: &'static Leaves,
    }
    impl Fixture {
        #[allow(unsafe_code, reason = "stores to the fixture's fresh record")]
        fn new(owner: Owner, shared: &crate::services::Services) -> Self {
            let vehicle = Box::leak(Box::new(crate::vehicle::VehicleServices {
                newgrf,
                ..VEHICLE
            }));
            let ground = Box::leak(Box::new(GroundServices {
                physics: &GROUND_VEHICLE,
            }));
            let shared = Box::leak(Box::new(crate::services::Services {
                local_company,
                ..*shared
            }));
            let leaves = Box::leak(Box::new(Leaves {
                ground,
                shared,
                vehicle,
                ..ROAD_LEAVES
            }));
            let record = crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                crate::vehicle_type::VehicleType::VEH_ROAD,
            );
            // SAFETY: A fresh record, which the fixture owns.
            unsafe {
                // A road vehicle of `ROADTYPE`, powered on road.
                (*(*record).road).roadtype = ROADTYPE.get();
                (*(*record).road).compatible_roadtypes = RoadTypes::from_base(1);
                (*record).index = VEHICLE_ID;
                (*record).owner = owner;
                (*record).tile = TILE;
                (*record).subtype = crate::ground_vehicle::set_front_engine(0);
                (*record).cargo_type = crate::cargo_type::CargoType::from_base(if BUS.get() {
                    BUS_CARGO
                } else {
                    TRUCK_CARGO
                });
            }
            Self { record, leaves }
        }
        fn part(&mut self) -> Part {
            let v = VehicleRef::of(self.record);
            Part::new(v, v.road())
        }
        #[expect(unsafe_code, reason = "borrows the fixture's road state")]
        fn state(&mut self) -> &mut crate::road::OpenTTDRoadState {
            // SAFETY: The live record's own state; each borrow ends with its statement.
            unsafe { &mut *(*self.record).road }
        }
        #[allow(unsafe_code, reason = "builds the entry's game over the leaked tables")]
        fn game(&self) -> Game<'static> {
            // SAFETY: The leaked tables outlive the test.
            unsafe { Game::new(self.leaves) }
        }
    }
    impl Drop for Fixture {
        #[allow(unsafe_code, reason = "releases the fixture's record")]
        fn drop(&mut self) {
            // SAFETY: The record came from `VehicleRecord::new`; a test that puts it in the hash
            // runs in its own process.
            unsafe { crate::vehicle::occupancy::fixture::free_vehicle(self.record) };
        }
    }

    /// `RoadVehArrivesAt`: for a bus or a truck on road or tram, owned by the local or
    /// another company, a first arrival stores the station bit, then adds the vehicle
    /// news with the headline of `RoadTypeIsRoad(v->roadtype)` and the station as its
    /// parameter, then the AI event of the owner and the game event. A station that
    /// already had a vehicle of the type gets nothing.
    #[test]
    fn road_veh_arrives_at_marks_the_station_then_reports_the_first_arrival() {
        // The native road type IDs, pinned here: `ROADTYPE_ROAD` 0 and `ROADTYPE_TRAM` 1.
        let cases = [
            (
                true,
                RoadType::from_underlying(0),
                StationHadVehicleOfType::HVOT_BUS,
                STR_NEWS_FIRST_BUS_ARRIVAL,
            ),
            (
                true,
                RoadType::from_underlying(1),
                StationHadVehicleOfType::HVOT_BUS,
                STR_NEWS_FIRST_PASSENGER_TRAM_ARRIVAL,
            ),
            (
                false,
                RoadType::from_underlying(0),
                StationHadVehicleOfType::HVOT_TRUCK,
                STR_NEWS_FIRST_TRUCK_ARRIVAL,
            ),
            (
                false,
                RoadType::from_underlying(1),
                StationHadVehicleOfType::HVOT_TRUCK,
                STR_NEWS_FIRST_CARGO_TRAM_ARRIVAL,
            ),
        ];
        let _types = DefaultRoadTypes::new();
        let (_, station) = station();
        ARRIVAL.set(station.st);
        take();
        crate::news_func::testing::observe(Some(first_effect));
        for (bus, road_type, bit, headline) in cases {
            ROADTYPE.set(road_type);
            BUS.set(bus);
            for owner in [LOCAL, CompanyID::from_base(LOCAL.base() + 1)] {
                let mut f = Fixture::new(owner, &SHARED);
                base_station_base::set_had_vehicle_of_type(
                    station.st,
                    StationHadVehicleOfType::HVOT_NONE,
                );
                HAD_AT_NEWS.set(None);
                f.game().road_veh_arrives_at(f.part(), station);
                assert_eq!(
                    base_station_base::had_vehicle_of_type(station.st),
                    bit,
                    "bus {bus}, road type {road_type:?}"
                );
                assert_eq!(HAD_AT_NEWS.get(), Some(bit), "stored before the news");
                let expected = vec![
                    Effect::News {
                        headline: encoded(headline.base(), &[Param::N(u64::from(STATION.base()))]),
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
                ];
                assert_eq!(
                    take(),
                    expected,
                    "bus {bus}, road type {road_type:?}, owner {owner:?}"
                );

                // Visited before: no news or event.
                f.game().road_veh_arrives_at(f.part(), station);
                assert_eq!(base_station_base::had_vehicle_of_type(station.st), bit);
                assert_eq!(take(), Vec::new());
            }
        }
        crate::news_func::testing::observe(None);
    }

    /// `SndPlayVehicleFx(SND_12_EXPLOSION, v)` of a crash, which finds the rating lowered.
    extern "C" fn explode_after_the_ratings(v: VehicleRef, sound: u16) {
        let explosion =
            crate::sound_type::SoundID::from(crate::sound_type::SoundFx::SND_12_EXPLOSION);
        assert_eq!((v.index(), sound), (VEHICLE_ID, explosion.base()));
        let rating = crate::station_service::fixture::rating(RATED_STATION.get());
        assert_eq!(rating, 200 - 160);
        EXPLOSIONS.set(EXPLOSIONS.get() + 1);
    }

    /// The command that runs the named test alone in a child, with `case` in `var`.
    fn child(name: &str, var: &str, case: &str) -> std::process::Command {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", name]).env(var, case);
        command
    }
    /// The station whose rating the crash lowers.
    const RATED: StationID = StationID::from_base(7);
    /// `RoadVehCrash`: the crash counts the driver, then the AI event of the owner and
    /// the game event (`CRASH_RV_LEVEL_CROSSING`, the victims and the owner), then the
    /// tile news: `STR_NEWS_ROAD_VEHICLE_CRASH_DRIVER` for one victim, otherwise
    /// `STR_NEWS_ROAD_VEHICLE_CRASH` with the victim count, `Accident` for the local
    /// company and `AccidentOther` otherwise; then the station ratings around, which
    /// each effect still sees unchanged; then the explosion, where the setting has it. Each case
    /// runs in a child, for its station index.
    #[test]
    #[expect(unsafe_code, reason = "indexes the child's station")]
    fn road_veh_crash_reports_events_then_news_before_the_ratings() {
        const NAME: &str =
            "road::tests::controller::road_veh_crash_reports_events_then_news_before_the_ratings";
        const CHILD: &str = "OPENTTD_ROAD_CRASH_CHILD";
        let Some(case) = std::env::var_os(CHILD) else {
            for case in ["0 3", "0 4", "4 3", "4 4"] {
                let status = child(NAME, CHILD, case).status().unwrap();
                assert_eq!(status.code(), Some(0), "case {case}");
            }
            return;
        };
        let case = case.into_string().unwrap();
        let (base_victims, owner) = case.split_once(' ').unwrap();
        let (base_victims, owner) = (
            base_victims.parse().unwrap(),
            CompanyID::from_base(owner.parse().unwrap()),
        );
        // The child holds the cargo registry to its end: the bus carries `BUS_CARGO`.
        std::mem::forget(tables::passengers_and_mail());
        BUS.set(true);
        crate::window_func::testing::take();
        let physics = Box::leak(Box::new(crate::ground_vehicle::Services {
            vehicle: tables::vehicles(&tables::Parts::new(
                Box::leak(Box::new(crate::services::Services {
                    random: tables::random_max,
                    ..SHARED
                })),
                |_, _| {},
            )),
            ..GROUND_VEHICLE
        }));
        let _map = crate::map_func::fixture::TestMap::new(6, 6);
        static DISASTER_SOUND: bool = true;
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            disaster_sound: &raw const DISASTER_SOUND,
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let (station_pool, st) = crate::test_kit::TestStations::rated(RATED, TILE, owner);
        RATED_STATION.set(st);
        let mut f = Fixture::new(
            owner,
            &crate::services::Services {
                map: crate::map_func::fixture::statics(),
                settings,
                station_pool,
                ..SHARED
            },
        );
        // SAFETY: The fixture's shared table; the child's station index is its own.
        unsafe { crate::station::spatial::openttd_rust_station_rebuild_index(f.leaves.shared) };
        let ground = Box::leak(Box::new(GroundServices { physics }));
        let vehicle = Box::leak(Box::new(crate::vehicle::VehicleServices {
            play_sound: explode_after_the_ratings,
            // SAFETY: The fixture's leaked table.
            ..unsafe { std::ptr::read(f.leaves.vehicle) }
        }));
        let leaves = Leaves {
            ground,
            vehicle,
            ..*f.leaves
        };
        f.leaves = Box::leak(Box::new(leaves));
        let victims = base_victims + 1; // the driver
        // `new ScriptEventVehicleCrashed(v->index, v->tile, CRASH_RV_LEVEL_CROSSING,
        // victims, v->owner)`, field by field, independent of its constructor.
        let crashed = ScriptEvent {
            r#type: ScriptEventType::ET_VEHICLE_CRASHED,
            vehicle: VEHICLE_ID.base(),
            other_vehicle: 0,
            tile: TILE.base(),
            // `CRASH_RV_LEVEL_CROSSING`, pinned here: the body supplies the named constant.
            crash_reason: CrashReason::from_underlying(1),
            victims,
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
        let headline = if victims == 1 {
            encoded(STR_NEWS_ROAD_VEHICLE_CRASH_DRIVER.base(), &[])
        } else {
            encoded(
                STR_NEWS_ROAD_VEHICLE_CRASH.base(),
                &[Param::N(u64::from(victims))],
            )
        };
        let expected = vec![
            Effect::ScriptEventNew(crashed),
            Effect::ScriptEventNew(crashed),
            Effect::News {
                headline,
                r#type: if owner == LOCAL {
                    NewsType::Accident
                } else {
                    NewsType::AccidentOther
                },
                style: NewsStyle::Thin,
                flags: NewsFlags::new(&[NewsFlag::NoTransparency, NewsFlag::Shaded]),
                ref1: NewsReference::Tile(TILE),
                ref2: NewsReference::None,
                data: None,
                advice_type: AdviceType::Invalid,
            },
        ];
        take();
        crate::news_func::testing::observe(Some(|_| {
            assert_eq!(
                crate::station_service::fixture::rating(RATED_STATION.get()),
                200
            );
        }));
        let part = f.part();
        tables::load(part.v, base_victims);
        f.game().road_veh_crash(part);
        crate::news_func::testing::observe(None);
        assert_eq!(take(), expected);
        assert_eq!(crate::station_service::fixture::rating(st), 200 - 160);
        assert_eq!(EXPLOSIONS.get(), 1);
    }

    extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
        std::process::exit(NOT_REACHED_EXIT);
    }
    extern "C" fn no_assertion(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {}
    const NOT_REACHED_EXIT: i32 = 41;

    /// `RoadVehicle::UpdateSpeed`: an acceleration model other than `AM_ORIGINAL` and
    /// `AM_REALISTIC` takes the switch's `default: NOT_REACHED()`. The native unreachable
    /// path ends the process, so the call runs in a child whose `NOT_REACHED` service
    /// exits with a code the parent checks.
    #[test]
    #[allow(unsafe_code, reason = "binds the native assertion policy in the child")]
    fn update_speed_of_an_unknown_acceleration_model_takes_the_native_unreachable_path() {
        const NAME: &str = "road::tests::controller::update_speed_of_an_unknown_acceleration_model_takes_the_native_unreachable_path";
        const CHILD: &str = "OPENTTD_ROAD_UPDATE_SPEED_CHILD";
        static MODEL: u8 = 2;
        if std::env::var_os(CHILD).is_none() {
            let status = child(NAME, CHILD, "1")
                .env(crate::services_assert::ISOLATED_CHILD, "1")
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(NOT_REACHED_EXIT));
            return;
        }
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            roadveh_acceleration_model: &raw const MODEL,
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let shared = crate::services::Services {
            settings,
            not_reached,
            map: crate::map_func::fixture::statics(),
            ..SHARED
        };
        let mut f = Fixture::new(LOCAL, &shared);
        // SAFETY: `Fixture::new` leaks the shared table, so it lives for the process, and
        // its map statics belong to this thread, which runs every assertion in the child.
        unsafe { crate::services_assert::bind_test_policy(no_assertion, &*f.leaves.shared) };
        let part = f.part();
        f.game().update_speed(part);
    }

    /// `RoadVehUpdateCache` asserts `v->type == VEH_ROAD`, then `v->IsFrontEngine()`,
    /// where the native build asserts. A non-front part fails the second: the native
    /// assertion policy, which ends the child here, gets the failed condition before
    /// any `NewGRF` cache or length is touched.
    #[test]
    #[allow(unsafe_code, reason = "stores to the fixture's record")]
    fn road_veh_update_cache_of_a_part_asserts_that_it_is_the_front_engine() {
        const NAME: &str = "road::tests::controller::road_veh_update_cache_of_a_part_asserts_that_it_is_the_front_engine";
        if crate::services_assert::isolate_test_exit(NAME) {
            return;
        }
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        }));
        // The entry's assertions follow the map descriptor's native policy.
        let shared = crate::services::Services {
            movement,
            map: crate::map_func::fixture::statics(),
            ..SHARED
        };
        let mut f = Fixture::new(LOCAL, &shared);
        let vehicle = Box::leak(Box::new(crate::vehicle::VehicleServices {
            newgrf,
            ..VEHICLE
        }));
        f.leaves = Box::leak(Box::new(Leaves {
            vehicle,
            ..*f.leaves
        }));
        // SAFETY: The fixture's record; a part has no front-engine bit.
        unsafe { (*f.record).subtype = 0 };
        let part = f.part();
        f.game().road_veh_update_cache(part, false);
    }

    /// `RoadVehUpdateCache` asserts `u->First() == v` for each part. `First()` returns the
    /// stored link, so a null first link fails the comparison: the native assertion
    /// handler, which ends the child here, gets the failed condition instead of a Rust
    /// panic on the null link.
    #[test]
    #[allow(unsafe_code, reason = "stores to the fixture's record")]
    fn road_veh_update_cache_asserts_a_null_first_link_through_the_native_handler() {
        const NAME: &str = "road::tests::controller::road_veh_update_cache_asserts_a_null_first_link_through_the_native_handler";
        if crate::services_assert::isolate_test_exit(NAME) {
            return;
        }
        extern "C" fn newgrf_with_cache() -> *const crate::newgrf_vehicle::Services {
            Box::leak(Box::new(crate::newgrf_vehicle::TEST_TABLE))
        }
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        }));
        // The entry's assertions follow the map descriptor's native policy.
        let shared = crate::services::Services {
            movement,
            map: crate::map_func::fixture::statics(),
            ..SHARED
        };
        let mut f = Fixture::new(LOCAL, &shared);
        let vehicle = Box::leak(Box::new(crate::vehicle::VehicleServices {
            newgrf: newgrf_with_cache,
            ..VEHICLE
        }));
        f.leaves = Box::leak(Box::new(Leaves {
            vehicle,
            ..*f.leaves
        }));
        // SAFETY: The fixture's front record; its first link is broken.
        unsafe { (*f.record).first = std::ptr::null_mut() };
        let part = f.part();
        f.game().road_veh_update_cache(part, false);
    }

    /// `IsStraightRoadTrackdir` is `(dir & 0x06) == 0` over the sixteen trackdirs, and
    /// asserts `IsValidTrackdirForRoadVehicle` first.
    #[test]
    fn is_straight_road_trackdir_matches_the_original_over_every_trackdir() {
        if crate::services_assert::isolate_test_record(
            "road::tests::controller::is_straight_road_trackdir_matches_the_original_over_every_trackdir",
        ) {
            return;
        }
        for dir in 0..16_u8 {
            let straight =
                crate::track_func::is_straight_road_trackdir(Trackdir::from_underlying(dir));
            assert_eq!(crate::services_assert::failure_count(), 0);
            assert_eq!(straight, matches!(dir, 0 | 1 | 8 | 9), "trackdir {dir}");
        }
        crate::track_func::is_straight_road_trackdir(Trackdir::INVALID_TRACKDIR);
        assert_eq!(crate::services_assert::failure_count(), 1);
    }

    /// The owners a scheduled bay arrival reaches: the bay's road stop, the station's
    /// loading queue, and the vehicle's orders and consist.
    struct Bay {
        stop: *mut RoadStop,
        station: *mut BaseStation,
    }
    thread_local! {
        static BAY: Cell<*const Bay> = const { Cell::new(std::ptr::null()) };
        static RECORD: Cell<*mut crate::vehicle_base::VehicleRecord> =
            const { Cell::new(std::ptr::null_mut()) };
        /// The bay's status when `BeginLoading` marks the vehicle dirty.
        static LOADING_STATUS: Cell<Option<u8>> = const { Cell::new(None) };
        /// The window calls made before `BeginLoading` marks the vehicle dirty.
        static ARRIVAL_WINDOWS: std::cell::RefCell<Vec<crate::window_func::testing::Effect>> =
            const { std::cell::RefCell::new(Vec::new()) };
        static ROAD_SIDE: Cell<u8> = const { Cell::new(0) };
    }
    #[allow(unsafe_code, reason = "reads the bay the test set")]
    fn bay() -> &'static Bay {
        // SAFETY: Set for the test's duration, before any entry.
        unsafe { &*BAY.get() }
    }
    extern "C" fn tick_counter() -> u64 {
        0
    }
    /// `GetNextStoppingStation` reads the record's order list, which the fixture leaves unset.
    extern "C" fn order_leaves() -> *const crate::orders::Leaves {
        thread_local! {
            static LEAVES: &'static crate::orders::Leaves =
                Box::leak(Box::new(crate::test_tables::ORDERS));
        }
        LEAVES.with(|leaves| std::ptr::from_ref(*leaves))
    }
    /// `RoadVehicle::MarkDirty`'s `UpdateViewport(true, false)` in `BeginLoading`, after its orders, unload preparation, window
    /// invalidation and `Station::MarkTilesDirty`: the first after `PrepareUnload` has linked the
    /// payment it made and cleared the front's flag.
    #[expect(
        unsafe_code,
        reason = "reads the live payment and the bay's road stop owner"
    )]
    extern "C" fn mark_dirty(v: VehicleRef, _: bool, _: bool) {
        let payment = v.cargo_payment();
        if payment.is_null() || LOADING_STATUS.get().is_some() {
            return;
        }
        // SAFETY: The payment `PrepareUnload` made.
        let (paid, station) = unsafe { ((*payment).front, (*payment).current_station) };
        assert_eq!((paid, station), (v.0.as_ptr(), STATION));
        assert!(
            !v.vehicle_flags()
                .test(crate::base_consist::VehicleFlag::LoadingFinished)
        );
        // SAFETY: The bay's live road stop owner; one byte read.
        LOADING_STATUS.set(Some(unsafe { (*bay().stop).status.base() }));
        ARRIVAL_WINDOWS.set(crate::window_func::testing::take());
    }
    /// Failed native assertions in the isolated child.
    static FAILED_CHECKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    extern "C" fn record_check(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        FAILED_CHECKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    /// The map of a bus bay of [`STATION`] at [`TILE`] and the station's rail tile; the arrays
    /// it reads.
    fn bay_map() -> (
        Vec<crate::map_func::BaseTileLayout>,
        Vec<crate::map_func::ExtendedTileLayout>,
    ) {
        let mut base: Vec<_> = (0..4096)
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
        let mut extended: Vec<_> = (0..4096)
            .map(|_| crate::map_func::ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        /* The bus bay of station 55: GFX 0 is a bay, not a drive-through stop. */
        let bay_tile = &mut base[TILE.base() as usize];
        bay_tile.r#type = crate::tile_type::TileType::MP_STATION.to_underlying() << 4;
        bay_tile.m2 = STATION.base();
        extended[TILE.base() as usize].m6 =
            crate::station_type::StationType::Bus.to_underlying() << 3;
        /* The station's one rail tile, for `Station::MarkTilesDirty(true)`. */
        let rail_tile = &mut base[RAIL_TILE.base() as usize];
        rail_tile.r#type = crate::tile_type::TileType::MP_STATION.to_underlying() << 4;
        rail_tile.m2 = STATION.base();
        extended[RAIL_TILE.base() as usize].m6 =
            crate::station_type::StationType::Rail.to_underlying() << 3;
        crate::map_func::fixture::set(
            crate::map_func::TileTypeAllocation {
                base: base.as_ptr(),
                extended: extended.as_ptr(),
                count: 4096,
                assertions: false,
            },
            6,
        );
        (base, extended)
    }
    /// A station with an entered bay, bound to the process-wide tables that find it until it
    /// drops. The map must be [`bay_map`]'s.
    struct BayStation {
        station_pool: *const *const crate::pool::PoolDescriptor,
        owners: Bay,
        previous_stations: *const crate::newgrf_airport::Services,
        previous_roadstops: *const crate::newgrf_roadstop::Services,
        previous_animation: *const crate::animated_tile::Services,
    }
    impl BayStation {
        #[expect(unsafe_code, reason = "stores to the fresh road stop")]
        fn new() -> Self {
            let (station_pool, StationHandle { st: station }) = station();
            let stations = crate::newgrf_airport::Services::with_shared(Box::leak(Box::new(
                crate::services::Services {
                    map: crate::map_func::fixture::statics(),
                    station_pool,
                    ..SHARED
                },
            )));
            let stations = Box::leak(Box::new(stations));
            // Serialized by the game-state test lock; restored below.
            let previous_stations = crate::newgrf_airport::exchange(stations);
            let roadstops = Box::leak(Box::new(crate::test_tables::ROAD_STOPS));
            let previous_roadstops = crate::newgrf_roadstop::exchange(roadstops);
            let animation = Box::leak(Box::new(crate::test_tables::ANIMATION));
            let previous_animation = crate::animated_tile::exchange(animation);

            assert!(ROADSTOP_POOL.can_allocate(1));
            let stop = RoadStop::create(&SHARED, TILE);
            // SAFETY: The fresh stop.
            unsafe { (*stop).status = RoadStopStatusFlags::from_base(0xFF) };
            base_station_base::set_bus_stops(station, stop);
            /* No custom graphics, so a cargo change marks no rail tile: `mark_dirty` aborts. */
            base_station_base::set_train_station(
                station,
                crate::tilearea::TileArea::new(RAIL_TILE, 1, 1),
            );
            Self {
                station_pool,
                owners: Bay { stop, station },
                previous_stations,
                previous_roadstops,
                previous_animation,
            }
        }
    }
    impl Drop for BayStation {
        #[expect(unsafe_code, reason = "releases the owners made in `new`")]
        fn drop(&mut self) {
            // SAFETY: The owners `new` made, each released once.
            unsafe {
                crate::station_service::loading_vehicles_clear(self.owners.station);
                RoadStop::delete(self.owners.stop);
                CARGO_PAYMENT_POOL.clean();
            }
            crate::animated_tile::exchange(self.previous_animation);
            crate::newgrf_roadstop::exchange(self.previous_roadstops);
            crate::newgrf_airport::exchange(self.previous_stations);
        }
    }
    /// A bus at the bay's stopping frame (state 32, frame 20), heading NE onto the pinned drive
    /// data of frame 21, (5, 7).
    #[expect(unsafe_code, reason = "stores to the fixture's record")]
    fn enter_bay(f: &mut Fixture) {
        // SAFETY: The fixture's live record.
        unsafe {
            let r = &mut *f.record;
            r.x_pos = 6;
            r.y_pos = 7;
            r.direction = crate::direction_type::Direction::DIR_NE;
        }
        f.state().state = crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying();
        f.state().frame = 20;
        f.state().roadtype = RoadType::ROADTYPE_ROAD;
    }
    /// `IndividualRoadVehicleController` at the stopping frame of a bus bay
    /// (`roadveh_cmd.cpp:1520-1540`) on a scheduled arrival at the bay's station: it frees
    /// the bay's entrance, sets the entered-stop bit and the last visited station, and
    /// `BeginLoading` runs with the entrance free. The controller returns before the bay
    /// tile marks the entrance busy again.
    #[test]
    #[allow(
        unsafe_code,
        reason = "swaps the process-wide tables and builds, reads and releases the bay's owners"
    )]
    fn scheduled_bay_arrival_frees_the_entrance_before_loading_begins() {
        /* The ground vehicle flag accessors check the vehicle type through the
         * process-wide native policy, bound in a child process. */
        if crate::services_assert::isolate_test_check(
            "road::tests::controller::scheduled_bay_arrival_frees_the_entrance_before_loading_begins",
            record_check,
        ) {
            return;
        }
        let _types = DefaultRoadTypes::new();
        let _map = bay_map();
        let bay_station = BayStation::new();
        let BayStation {
            station_pool,
            owners: ref bay_owners,
            ..
        } = bay_station;
        let stop = bay_owners.stop;
        BAY.set(bay_owners);

        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            road_side: ROAD_SIDE.with(Cell::as_ptr).cast_const(),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let shared = Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            settings,
            station_pool,
            tick_counter,
            ..SHARED
        }));
        let mut f = Fixture::new(LOCAL, shared);
        let vehicles: &'static crate::vehicle::VehicleServices =
            Box::leak(Box::new(crate::vehicle::VehicleServices {
                maintenance: &crate::test_tables::MAINTENANCE,
                orders: tables::orders,
                ..*f.game().vs
            }));
        // `BeginLoading` ends with `RoadVehicle::MarkDirty`.
        tables::bind_scheduler(
            vehicles,
            crate::vehicle::scheduler::SchedulerServices {
                train: tables::train_leaves(mark_dirty),
                ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
            },
        );
        VehicleRef::of(f.record).set_engine_type(tables::PLAIN_ENGINE);
        let v = VehicleRef::of(f.record);
        v.set_vehicle_flag(crate::base_consist::VehicleFlag::LoadingFinished, true);
        // SAFETY: The fixture's live record.
        unsafe {
            let order = &mut (*(*f.record).orders).current_order;
            order.r#type = OrderType::OT_GOTO_STATION.to_underlying();
            order.dest = STATION.base();
        }
        let orders = Box::leak(Box::new(crate::orders::Leaves {
            base: vehicles,
            ..crate::test_tables::ORDERS
        }));
        let common = Box::leak(Box::new(crate::vehicle_transactions::CommonServices {
            vehicles,
            orders,
            ..crate::test_tables::VEHICLE_COMMON
        }));
        let refit = Box::leak(Box::new(crate::vehicle_transactions::refit::Services {
            common,
            ..crate::vehicle_transactions::refit::Services::TEST_TABLE
        }));
        let station = Box::leak(Box::new(crate::station_service::World {
            shared,
            ..crate::test_tables::STATION_WORLD
        }));
        let links = Box::leak(Box::new(crate::station_service::Links {
            vehicle_resolver: Box::leak(Box::new(crate::newgrf_vehicle::TEST_TABLE)),
            ..crate::test_tables::STATION_LINKS
        }));
        let loading = Box::leak(Box::new(crate::station_service::Loading {
            cargo: Box::leak(Box::new(crate::cargo_storage::Services {
                payment: &crate::test_tables::CARGO,
                shared: Box::leak(Box::new(SHARED)),
            })),
            vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                orders: order_leaves,
                ..crate::test_tables::VEHICLE
            })),
            ..crate::test_tables::STATION_LOADING
        }));
        thread_local! {
            static VISITS: Cell<*const crate::vehicle::visits::Services> =
                const { Cell::new(std::ptr::null()) };
        }
        VISITS.set(Box::leak(Box::new(crate::vehicle::visits::Services {
            shared: f.game().ss,
            station,
            loading,
            refit,
            links,
            ..crate::test_tables::VISITS
        })));
        extern "C" fn visits() -> *const crate::vehicle::visits::Services {
            VISITS.get()
        }
        f.leaves = Box::leak(Box::new(Leaves {
            vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                visits,
                ..*vehicles
            })),
            ..*f.leaves
        }));

        /* The station had a bus before: no news. */
        RECORD.set(f.record);
        enter_bay(&mut f);
        BUS.set(true);
        base_station_base::set_had_vehicle_of_type(
            bay_owners.station,
            StationHadVehicleOfType::HVOT_BUS,
        );
        LOADING_STATUS.set(None);
        take();
        crate::window_func::testing::take();

        let part = f.part();
        let moved = f.game().individual_road_vehicle_controller(part, None);
        assert_eq!(FAILED_CHECKS.load(std::sync::atomic::Ordering::Relaxed), 0);

        assert!(!moved, "the arrival returns false");
        assert_eq!(
            LOADING_STATUS.get(),
            Some(0x7F),
            "BeginLoading runs with the entrance freed"
        );
        {
            use crate::window_func::testing::Effect;
            use crate::window_type::{WindowClass, WindowNumber};
            // `vehicle.cpp:2296-2299`, in order, before `Station::MarkTilesDirty(true)`: the
            // owner's road vehicle list, the view's start/stop widget, the details and the
            // station's view.
            let windows = ARRIVAL_WINDOWS.take();
            assert_eq!(
                windows[windows.len().saturating_sub(4)..],
                [
                    Effect::SetWindowDirty(
                        WindowClass::WC_ROADVEH_LIST,
                        WindowNumber::from_base(LOCAL.base().into())
                    ),
                    Effect::SetWindowWidgetDirty(
                        WindowClass::WC_VEHICLE_VIEW,
                        WindowNumber::from(VEHICLE_ID),
                        crate::widgets::vehicle_widget::VehicleViewWidgets::WID_VV_START_STOP
                            .to_underlying(),
                    ),
                    Effect::SetWindowDirty(
                        WindowClass::WC_VEHICLE_DETAILS,
                        WindowNumber::from(VEHICLE_ID)
                    ),
                    Effect::SetWindowDirty(
                        WindowClass::WC_STATION_VIEW,
                        WindowNumber::from_base(STATION.base().into())
                    ),
                ]
            );
        }
        // SAFETY: The live owners.
        unsafe {
            assert_eq!(
                (*stop).status.base(),
                0x7F,
                "the bay tile does not mark it busy again"
            );
            assert_eq!(
                f.state().state,
                crate::roadveh::RoadVehicleStates::RVSB_IN_ROAD_STOP.to_underlying()
                    | (1 << crate::roadveh::RoadVehicleStates::RVS_ENTERED_STOP.to_underlying())
            );
            assert_eq!((*f.record).last_station_visited, STATION);
            assert_eq!(
                (*f.record).load_unload_ticks,
                1,
                "PrepareUnload starts unloading at the first moment"
            );
            assert_eq!(
                (*(*f.record).orders).current_order.r#type & 0x0F,
                OrderType::OT_LOADING.to_underlying()
            );
            assert_eq!(
                crate::station_service::loading_vehicles_size(bay_owners.station),
                1,
                "PrepareUnload queued the vehicle at the station"
            );
            assert_eq!(
                crate::station_service::loading_vehicles_value(
                    crate::station_service::loading_vehicles_begin(bay_owners.station)
                ),
                f.record
            );
        }
        assert_eq!(take(), Vec::new());

        BAY.set(std::ptr::null());
    }

    /// The same frame for a bus with no order (`roadveh_cmd.cpp:1520-1560`): it enters the stop
    /// and stores the station, but starts no loading. The bay tile marks the entrance busy
    /// again, the start sound plays, and the bus moves to the next frame.
    #[test]
    #[expect(
        unsafe_code,
        reason = "reads the bay's owners and the fixture's record"
    )]
    fn a_bay_s_stopping_frame_without_a_station_order_starts_no_loading() {
        if crate::services_assert::isolate_test_check(
            "road::tests::controller::a_bay_s_stopping_frame_without_a_station_order_starts_no_loading",
            record_check,
        ) {
            return;
        }
        thread_local! {
            static SOUNDS: Cell<u32> = const { Cell::new(0) };
        }
        extern "C" fn sound(_: VehicleRef, event: VehicleSoundEvent) -> bool {
            assert!(event == VehicleSoundEvent::VSE_START);
            SOUNDS.set(SOUNDS.get() + 1);
            true
        }
        extern "C" fn viewport(_: VehicleRef, _: bool, _: bool) {}
        let _types = DefaultRoadTypes::new();
        let _map = bay_map();
        let bay_station = BayStation::new();
        let mut world = crate::services::Services {
            map: crate::map_func::fixture::statics(),
            settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                road_side: ROAD_SIDE.with(Cell::as_ptr).cast_const(),
                ..crate::settings_type::SettingAddresses::NULL
            })),
            station_pool: bay_station.station_pool,
            ..SHARED
        };
        world.movement = Box::leak(Box::new(crate::movement::MovementServices {
            shared: Box::leak(Box::new(world)),
            ..crate::test_tables::MOVEMENT
        }));
        BUS.set(true);
        let mut f = Fixture::new(LOCAL, &world);
        f.leaves = Box::leak(Box::new(Leaves {
            vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                play_vehicle_sound: sound,
                ..*f.game().vs
            })),
            ground: Box::leak(Box::new(GroundServices {
                physics: Box::leak(Box::new(crate::ground_vehicle::Services {
                    viewport,
                    ..GROUND_VEHICLE
                })),
            })),
            ..*f.leaves
        }));
        enter_bay(&mut f);
        take();
        crate::window_func::testing::take();

        let part = f.part();
        let moved = f.game().individual_road_vehicle_controller(part, None);
        assert_eq!(FAILED_CHECKS.load(std::sync::atomic::Ordering::Relaxed), 0);

        assert!(moved, "the bus moves on");
        assert_eq!((f.state().state, f.state().frame), (32 | 1 << 2, 21));
        assert_eq!(SOUNDS.get(), 1);
        assert_eq!(
            crate::window_func::testing::take(),
            [crate::window_func::testing::Effect::SetWindowWidgetDirty(
                crate::window_type::WindowClass::WC_VEHICLE_VIEW,
                crate::window_type::WindowNumber::from(VEHICLE_ID),
                crate::widgets::vehicle_widget::VehicleViewWidgets::WID_VV_START_STOP
                    .to_underlying(),
            )]
        );
        // SAFETY: The live owners and record.
        unsafe {
            assert_eq!(
                (*bay_station.owners.stop).status.base(),
                0xFF,
                "the bay tile marks the freed entrance busy again"
            );
            let r = &*f.record;
            assert_eq!((r.x_pos, r.y_pos), (5, 7));
            assert_eq!(r.last_station_visited, STATION);
            assert_eq!(
                (*r.orders).current_order.r#type & 0x0F,
                OrderType::OT_NOTHING.to_underlying()
            );
            assert_eq!(
                crate::station_service::loading_vehicles_size(bay_station.owners.station),
                0
            );
        }
        assert_eq!(take(), Vec::new());
    }

    thread_local! {
        /// The road speed reads of the search's followed tiles since the last reset.
        static FOLLOWED: Cell<u32> = const { Cell::new(0) };
        /// The orders marked dirty by the service handler since the last reset.
        static DEPOT_ORDERS: Cell<u32> = const { Cell::new(0) };
        /// The serviced vehicle, and its view window's number.
        static SERVICE_VEHICLE: Cell<Option<(VehicleRef, i32)>> = const { Cell::new(None) };
        /// The company pool: the owner, company 0, services its road vehicles every day.
        static SERVICE_IDENTITY: &'static crate::company_identity::Services = {
            let companies = crate::test_kit::TestCompanies::new().leak();
            companies.add(crate::company_type::CompanyID::from_base(0), |c| {
                c.settings.vehicle.servint_roadveh = 1;
            });
            companies.identity(&crate::test_tables::COMPANY_IDENTITY)
        };
        static SERVICE_PENALTY: Cell<u32> = const { Cell::new(0) };
    }
    /// `GetRoadTypeInfo(rt)->max_speed` of a followed tile: counted, no limit.
    extern "C" fn service_road_type_speed(_: crate::road_type::RoadType) -> u16 {
        FOLLOWED.set(FOLLOWED.get() + 1);
        0
    }
    extern "C" fn service_company() -> *const crate::company::Services {
        thread_local! {
            static COMPANY: crate::company::Services = crate::company::Services {
                identity: SERVICE_IDENTITY.with(|i| *i),
                ..crate::test_tables::COMPANY
            };
        }
        COMPANY.with(std::ptr::from_ref)
    }
    /// The orders `NeedsAutomaticServicing` searches: the vehicle has no order list, so no
    /// depot order.
    extern "C" fn service_orders() -> *const crate::orders::Leaves {
        thread_local! {
            static ORDERS: crate::orders::Leaves = const { crate::test_tables::ORDERS };
        }
        ORDERS.with(std::ptr::from_ref)
    }
    /// The owner `NeedsServicing` looks up before its interval tests.
    /// Service intervals in days.
    extern "C" fn service_wallclock(_: bool) -> bool {
        false
    }
    /// Each order the handler sends to the depot, observed at the start/stop button's
    /// `SetWindowWidgetDirty(WC_VEHICLE_VIEW, v->index, WID_VV_START_STOP)`: a go-to-depot order
    /// for depot 55, with implicit orders suppressed.
    fn service_start_stop_dirty(effect: &crate::window_func::testing::Effect) {
        let crate::window_func::testing::Effect::SetWindowWidgetDirty(class, number, widget) =
            *effect
        else {
            return;
        };
        let (v, index) = SERVICE_VEHICLE.get().unwrap();
        assert_eq!(
            (class, number.base(), widget),
            (
                crate::window_type::WindowClass::WC_VEHICLE_VIEW,
                index,
                crate::widgets::vehicle_widget::VehicleViewWidgets::WID_VV_START_STOP
                    .to_underlying()
            )
        );
        let order = v.current_order();
        assert_eq!(order.get_type(), OrderType::OT_GOTO_DEPOT);
        assert_eq!(order.get_destination().base(), 55);
        assert!(crate::bitmath_func::has_bit(
            v.get_ground_vehicle_flags(),
            crate::ground_vehicle::GroundVehicleFlags::GVF_SUPPRESS_IMPLICIT_ORDERS.to_underlying()
        ));
        DEPOT_ORDERS.set(DEPOT_ORDERS.get() + 1);
    }

    /// A road vehicle of company 0, which services its road vehicles every day, over this
    /// thread's map, with the tables `CheckIfRoadVehNeedsService` reaches. Each order it is
    /// given is observed by [`service_start_stop_dirty`].
    fn service_fixture() -> Fixture {
        /* The pf.yapf road settings the search reads, at their defaults. */
        let yapf = Box::leak(Box::new([10_000_u32, 200, 300, 800, 800, 1500, 100]));
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            maximum_go_to_depot_penalty: SERVICE_PENALTY.with(Cell::as_ptr).cast_const(),
            max_search_nodes: &raw const yapf[0],
            road_slope_penalty: &raw const yapf[1],
            road_crossing_penalty: &raw const yapf[2],
            road_stop_penalty: &raw const yapf[3],
            road_stop_occupied_penalty: &raw const yapf[4],
            road_stop_bay_occupied_penalty: &raw const yapf[5],
            road_curve_penalty: &raw const yapf[6],
            no_servicing_if_no_breakdowns: Box::leak(Box::new(false)),
            vehicle_breakdowns: Box::leak(Box::new(0)),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            road_type_speed: service_road_type_speed,
            ..crate::test_tables::MOVEMENT
        }));
        let shared: &'static crate::services::Services =
            Box::leak(Box::new(crate::services::Services {
                map: crate::map_func::fixture::statics(),
                settings,
                movement,
                ..SHARED
            }));
        movement.shared = shared;
        let mut f = Fixture::new(CompanyID::from_base(0), shared);
        let commands = Box::leak(Box::new(crate::services::CommandServices {
            company: service_company,
            ..crate::test_tables::COMMANDS
        }));
        let transactions = Box::leak(Box::new(crate::fleet::transactions::Services {
            commands,
            ..crate::test_tables::FLEET_TRANSACTIONS
        }));
        let maintenance = Box::leak(Box::new(crate::vehicle::maintenance::Services {
            clock: Box::leak(Box::new(crate::timer_game_common::ClockServices {
                using_wallclock_units: service_wallclock,
                ..crate::test_tables::CLOCK
            })),
            company: SERVICE_IDENTITY.with(|i| *i),
            shared,
            transaction: transactions,
            ..crate::test_tables::MAINTENANCE
        }));
        crate::timer_game_common::set_economy_date(
            crate::timer_game_economy::EconomyDate::from_base(1),
        );
        movement.vehicle = f.leaves.vehicle;
        /* IsChainInDepot reads the map through the ground services' shared table. */
        let physics = Box::leak(Box::new(crate::ground_vehicle::Services {
            capabilities: Box::leak(Box::new(
                crate::engine_capabilities::test_table_with_shared(shared),
            )),
            ..GROUND_VEHICLE
        }));
        f.leaves = Box::leak(Box::new(Leaves {
            ground: Box::leak(Box::new(GroundServices { physics })),
            vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                maintenance,
                orders: service_orders,
                ..*f.game().vs
            })),
            ..*f.leaves
        }));
        movement.orders = &crate::test_tables::ORDERS;
        BUS.set(true);
        f.state().roadtype = RoadType::ROADTYPE_ROAD;
        let v = VehicleRef::of(f.record);
        SERVICE_VEHICLE.set(Some((v, v.index().base() as i32)));
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(service_start_stop_dirty));
        f
    }

    /// `CheckIfRoadVehNeedsService` (`roadveh_cmd.cpp`) of a stopped bus due for service
    /// on a straight road, searching the real road YAPF over a fixture map for a depot
    /// within `maximum_go_to_depot_penalty`. The vehicle at tile 2080 faces north-east
    /// (`TRACKDIR_X_NE`); the depot's south-west entrance faces it. With the depot one
    /// tile on, at cost 100, a penalty of 99 orders nothing and 100 orders the depot.
    /// With the depot three tiles on, a penalty of 150 ends the search on the second
    /// road tile (cost 200) before following it, where an unlimited search follows on
    /// to the depot: the road speed of each followed tile counts the follows.
    #[test]
    #[allow(
        unsafe_code,
        reason = "stores to the fixture's record and releases its order owner"
    )]
    fn service_search_orders_the_depot_only_within_the_configured_penalty() {
        /* The ground vehicle accessors check the vehicle type through the process-wide
         * native policy, and the search takes the process-wide YAPF scratch: run in a
         * child process. */
        if crate::services_assert::isolate_test_check(
            "road::tests::controller::service_search_orders_the_depot_only_within_the_configured_penalty",
            record_check,
        ) {
            return;
        }
        let _types = DefaultRoadTypes::new();
        const VEHICLE_TILE: TileIndex = TileIndex::from_base(32 + 32 * 64);
        let road = |kind: &mut crate::map_func::BaseTileLayout, m5: u8| {
            kind.r#type = crate::tile_type::TileType::MP_ROAD.to_underlying() << 4;
            kind.m5 = m5;
        };
        let depot = (crate::road_map::RoadTileType::Depot.to_underlying() << 6)
            | crate::direction_type::DiagDirection::DIAGDIR_SW.to_underlying();
        let mut base: Vec<_> = (0..4096)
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
        let extended: Vec<_> = (0..4096)
            .map(|_| crate::map_func::ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        road(
            &mut base[VEHICLE_TILE.base() as usize],
            crate::road_type::RoadBits::ROAD_X.to_underlying(),
        );
        road(&mut base[VEHICLE_TILE.base() as usize - 1], depot);
        base[VEHICLE_TILE.base() as usize - 1].m2 = 55; // the depot's index
        let install = |base: &[crate::map_func::BaseTileLayout]| {
            crate::map_func::fixture::set(
                crate::map_func::TileTypeAllocation {
                    base: base.as_ptr(),
                    extended: extended.as_ptr(),
                    count: 4096,
                    assertions: true,
                },
                6,
            );
        };
        install(&base);

        let mut f = service_fixture();

        /* A stopped vehicle with no order heading north-east, due for service. */
        let day = |f: &mut Fixture, penalty: u32| {
            SERVICE_PENALTY.set(penalty);
            FOLLOWED.set(0);
            DEPOT_ORDERS.set(0);
            // SAFETY: The fixture's live record and owners.
            unsafe {
                let r = &mut *f.record;
                r.tile = VEHICLE_TILE;
                r.dest_tile = TileIndex::from_base(42);
                r.cur_speed = 0;
                (*r.ground).flags = 0;
                (*r.orders).current_order = crate::orders::Order {
                    r#type: OrderType::OT_NOTHING.to_underlying(),
                    flags: 0,
                    dest: 0,
                    refit_cargo: 0,
                    wait_time: 0,
                    travel_time: 0,
                    max_speed: 0,
                };
            }
            f.state().state = Trackdir::TRACKDIR_X_NE.to_underlying();
            let part = f.part();
            f.game().check_if_road_veh_needs_service(part);
            // SAFETY: The fixture's live record.
            unsafe { (*f.record).dest_tile }
        };

        /* The depot one tile on costs 100. */
        assert_eq!(
            day(&mut f, 99),
            TileIndex::from_base(42),
            "a penalty below the depot's cost"
        );
        assert_eq!((DEPOT_ORDERS.get(), FOLLOWED.get()), (0, 0));
        assert_eq!(day(&mut f, 100), VEHICLE_TILE - 1, "a penalty covering it");
        assert_eq!((DEPOT_ORDERS.get(), FOLLOWED.get()), (1, 0));

        /* The depot three tiles on costs 300. */
        road(
            &mut base[VEHICLE_TILE.base() as usize - 1],
            crate::road_type::RoadBits::ROAD_X.to_underlying(),
        );
        road(
            &mut base[VEHICLE_TILE.base() as usize - 2],
            crate::road_type::RoadBits::ROAD_X.to_underlying(),
        );
        base[VEHICLE_TILE.base() as usize - 1].m2 = 0;
        road(&mut base[VEHICLE_TILE.base() as usize - 3], depot);
        base[VEHICLE_TILE.base() as usize - 3].m2 = 55;
        install(&base);
        assert_eq!(
            day(&mut f, 150),
            TileIndex::from_base(42),
            "the search stops at its limit"
        );
        assert_eq!(
            (DEPOT_ORDERS.get(), FOLLOWED.get()),
            (0, 1),
            "one tile is followed before the second exceeds the penalty"
        );
        FOLLOWED.set(0);
        let part = f.part();
        let unlimited = f.game().find_closest_road_depot(part, 0);
        assert_eq!(
            (unlimited.tile, unlimited.best_length),
            (VEHICLE_TILE - 3, 300),
            "an unlimited search reaches the depot"
        );
        assert!(
            FOLLOWED.get() > 1,
            "an unlimited search follows past the limited one's last tile"
        );
        assert_eq!(FAILED_CHECKS.load(std::sync::atomic::Ordering::Relaxed), 0);
        crate::window_func::testing::observe(None);
    }

    /// `CheckIfRoadVehNeedsService` of a chain on a depot tile. While the front moves, or a
    /// part is still outside, the vehicle gets an order to that depot, at distance zero, which
    /// clears its path. Only a stationary chain wholly in the depot is serviced there.
    #[test]
    #[expect(unsafe_code, reason = "stores to and reads the fixture's two records")]
    fn only_a_stationary_chain_wholly_in_the_depot_is_serviced() {
        /* The search statics and the dates are process-wide, and the ground vehicle accessors
         * check through the process-wide native policy: run in a child process. */
        if crate::services_assert::isolate_test_check(
            "road::tests::controller::only_a_stationary_chain_wholly_in_the_depot_is_serviced",
            record_check,
        ) {
            return;
        }
        const DEPOT: TileIndex = TileIndex::from_base(3091);
        const IN_DEPOT: u8 = RoadVehicleStates::RVSB_IN_DEPOT.to_underlying();
        let _types = DefaultRoadTypes::new();
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        map.set_tile_type(DEPOT, crate::tile_type::TileType::MP_ROAD);
        map.set_m5(
            DEPOT,
            crate::road_map::RoadTileType::Depot.to_underlying() << 6,
        );
        map.set_m2(DEPOT, 55); // Its depot index.
        let mut f = service_fixture();
        let engine = Box::leak(Box::new(crate::engine::Lifecycle::default()));
        engine.reliability = 0x9876;
        f.leaves = Box::leak(Box::new(Leaves {
            vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                engine_pool: crate::test_kit::TestEngines::one(tables::PLAIN_ENGINE, engine),
                ..*f.game().vs
            })),
            ..*f.leaves
        }));
        crate::timer_game_common::set_economy_date(
            crate::timer_game_economy::EconomyDate::from_base(0x0102_0304),
        );
        crate::timer_game_common::set_calendar_date(
            crate::timer_game_calendar::CalendarDate::from_base(-0x1_2345),
        );
        SERVICE_PENALTY.set(300);
        let front = VehicleRef::of(f.record);
        let tail = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            crate::vehicle_type::VehicleType::VEH_ROAD,
        ));
        tables::link(front, tail);
        for (speed, tail_state, serviced) in
            [(5, IN_DEPOT, false), (0, 1, false), (0, IN_DEPOT, true)]
        {
            DEPOT_ORDERS.set(0);
            for (v, state) in [(front, IN_DEPOT), (tail, tail_state)] {
                v.set_engine_type(tables::PLAIN_ENGINE);
                v.set_tile(DEPOT);
                v.set_cur_speed(speed);
                v.set_date_of_last_service(crate::timer_game_economy::EconomyDate::from_base(0));
                v.set_date_of_last_service_newgrf(
                    crate::timer_game_calendar::CalendarDate::from_base(7),
                );
                v.set_breakdowns_since_last_service(5);
                v.set_reliability(0x1234);
                v.set_breakdown_chance(12);
                // SAFETY: The live record's own road state.
                unsafe { (*v.road()).fields.state = state };
            }
            front.set_dest_tile(TileIndex::from_base(42));
            // SAFETY: The front's live order and road states.
            unsafe {
                (*(*f.record).orders).current_order = crate::orders::Order::default();
                (*front.road()).path = vec![PathElement {
                    trackdir: 10,
                    tile: 10815,
                }];
            }
            f.game().check_if_road_veh_needs_service(Part::of(front));
            let case = format!("speed {speed}, tail state {tail_state}");
            for v in [front, tail] {
                assert_eq!(
                    (
                        v.date_of_last_service().base(),
                        v.date_of_last_service_newgrf().base(),
                        v.breakdowns_since_last_service(),
                        v.reliability(),
                        v.breakdown_chance(),
                    ),
                    if serviced {
                        (0x0102_0304, -0x1_2345, 0, 0x9876, 3)
                    } else {
                        (0, 7, 5, 0x1234, 12)
                    },
                    "{case}"
                );
            }
            assert_eq!(DEPOT_ORDERS.get(), u32::from(!serviced), "{case}");
            // SAFETY: The front's live road state.
            let path = unsafe { openttd_rust_road_path_size(front.road()) };
            assert_eq!(
                (front.dest_tile(), path),
                if serviced {
                    (TileIndex::from_base(42), 1)
                } else {
                    (DEPOT, 0)
                },
                "{case}"
            );
        }
        assert_eq!(FAILED_CHECKS.load(std::sync::atomic::Ordering::Relaxed), 0);
        crate::window_func::testing::observe(None);
    }

    /// `RoadVehicle::Tick` of a front engine wraps `tick_counter`, `running_ticks` and
    /// `current_order_time`, a stopped one without counting a running tick. A breakdown under
    /// way ends the controller after them.
    #[test]
    fn a_front_engine_s_tick_wraps_its_counters() {
        let map = crate::map_func::fixture::TestMap::new(6, 6);
        let mut f = Fixture::new(LOCAL, map.shared());
        let v = VehicleRef::of(f.record);
        v.set_breakdown_ctr(1);
        for (status, running) in [
            (VehStates::from_base(0), 0),
            (VehStates::from_element(VehState::Stopped), u8::MAX),
        ] {
            v.set_vehstatus(status);
            v.set_tick_counter(u8::MAX);
            v.set_running_ticks(u8::MAX);
            v.set_current_order_time(i32::MAX);
            v.set_breakdown_delay(5);
            let part = f.part();
            assert!(f.game().tick(part));
            assert_eq!(
                (v.tick_counter(), v.running_ticks(), v.current_order_time()),
                (0, running, i32::MIN)
            );
            assert_eq!(v.breakdown_delay(), 4);
        }
    }

    thread_local! {
        /// The property callback's answers for the length of the front and of the part behind
        /// it, and for the speed.
        static ANSWERS: Cell<[u16; 3]> = const { Cell::new([0; 3]) };
        static RESOLVER: Cell<*const crate::newgrf_vehicle::Services> =
            const { Cell::new(std::ptr::null()) };
        /// The engines that `VehicleLengthChanged` reported.
        static LENGTH_ERRORS: std::cell::RefCell<Vec<u16>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    extern "C" fn cache_resolver() -> *const crate::newgrf_vehicle::Services {
        RESOLVER.get()
    }
    extern "C" fn length_error(
        engine: u16,
        part1: u32,
        part2: u32,
        bug: crate::newgrf_config::GRFBug,
        critical: bool,
    ) {
        use crate::table::strings::{STR_NEWGRF_BROKEN, STR_NEWGRF_BROKEN_VEHICLE_LENGTH};
        assert_eq!(
            (part1, part2, bug, critical),
            (
                STR_NEWGRF_BROKEN.base(),
                STR_NEWGRF_BROKEN_VEHICLE_LENGTH.base(),
                crate::newgrf_config::GRFBug::VehLength,
                true
            )
        );
        LENGTH_ERRORS.with_borrow_mut(|errors| errors.push(engine));
    }
    #[expect(unsafe_code, reason = "reads the evaluating record")]
    extern "C" fn answer_property(
        _: *const crate::newgrf_spritegroup::SpriteGroup,
        ro: *mut crate::newgrf_spritegroup::ResolverObject,
    ) -> crate::newgrf_spritegroup::ResultValue {
        use crate::newgrf_spritegroup::ResolverResult;
        // SAFETY: The evaluator passes its live vehicle record.
        let (property, engine) = unsafe {
            (
                (*ro).callback_param1,
                crate::newgrf_vehicle::test_self_scope(ro).self_type.base(),
            )
        };
        let [front, part, speed] = ANSWERS.get();
        let asks = |p: PropertyID| property == u32::from(p.to_underlying());
        let answer = if asks(PropertyID::PROP_ROADVEH_SPEED) {
            speed
        } else if asks(PropertyID::PROP_ROADVEH_CARGO_AGE_PERIOD) {
            // Always the engine's.
            crate::newgrf_callbacks::CALLBACK_FAILED
        } else {
            assert!(
                asks(PropertyID::PROP_ROADVEH_SHORTEN_FACTOR),
                "property {property:#x}"
            );
            if engine == 0 { front } else { part }
        };
        if answer == crate::newgrf_callbacks::CALLBACK_FAILED {
            return ResolverResult::Monostate.into();
        }
        ResolverResult::CallbackResult(answer).into()
    }
    extern "C" fn property_groups() -> *const crate::newgrf_spritegroup::Services {
        thread_local! {
            static TABLE: &'static crate::newgrf_spritegroup::Services =
                Box::leak(Box::new(crate::newgrf_spritegroup::native_table(answer_property)));
        }
        TABLE.with(|t| std::ptr::from_ref(*t))
    }

    /// `RoadVehUpdateCache` with version 8 engines. A failed length callback takes the
    /// engine's `shorten_factor`; a result of 8 or more reports the unknown result once, for
    /// the file of that part's engine, and is clamped to 7. A failed speed callback takes the
    /// engine's speed, and an answer is in units of 2 km-ish/h, stored in halves. Each part
    /// keeps its engine's cargo age period. `VehicleLengthChanged` runs only under
    /// `same_length`, for each part whose length changed: once for each engine, then until
    /// its file's bug is shown. The front's file has no config, which only the second change of
    /// one engine reads.
    #[test]
    #[expect(unsafe_code, reason = "a field-sized store to the fixture's record")]
    fn update_cache_takes_the_callback_results_or_the_engine_s_properties() {
        use crate::gamelog_internal::{GamelogActionType, LoggedChange, LoggedChangeGRFBug};
        const FAILED: u16 = crate::newgrf_callbacks::CALLBACK_FAILED;
        const PART_FILE: u32 = 0x5241_4232;
        let engine = |grfid, shorten_factor, max_speed, cargo_age_period| {
            let mut file = crate::newgrf::GRFFile::new();
            file.grfid = grfid;
            file.grf_version = 8;
            let mut engine = crate::engine::Lifecycle::default();
            engine.r#type = VehicleType::VEH_ROAD;
            engine.vehicle_info_type = VehicleType::VEH_ROAD;
            engine.vehicle_info = crate::engine::records::VehicleInfo {
                road: crate::engine::records::RoadVehicleInfo {
                    shorten_factor,
                    max_speed,
                    visual_effect: 1
                        << crate::engine_type::VisualEffect::VE_DISABLE_EFFECT.to_underlying(),
                    ..Default::default()
                },
            };
            engine.info.cargo_age_period = cargo_age_period;
            engine.bindings.grf_prop.grfid = grfid;
            engine.bindings.grf_prop.grffile = std::ptr::from_ref(Box::leak(Box::new(file))).cast();
            engine
        };
        // The report looks its config up by the part's engine: the front's file has none.
        crate::newgrf_commons::callback_tests::with_config(
            PART_FILE,
            crate::newgrf_config::GRFBugs::EMPTY,
            || {
                use crate::newgrf_commons::callback_tests::reports;
                crate::gamelog::tests::clear();
                let _store = crate::newgrf_spritegroup::temp_store_lock();
                let map = crate::map_func::fixture::TestMap::new(6, 6);
                let mut engines = crate::test_kit::TestEngines::new();
                for (id, engine) in [
                    (0, engine(0x5241_4231, 2, 99, 29)),
                    (9, engine(PART_FILE, 4, 50, 31)),
                ] {
                    let engine = engines.add(crate::engine_type::EngineID::from_base(id), engine);
                    crate::newgrf_vehicle::give_test_group(engine.0.as_ptr());
                }
                let mut f = Fixture::new(LOCAL, map.shared());
                RESOLVER.set(Box::leak(Box::new(
                    crate::newgrf_vehicle::TEST_TABLE
                        .with_capabilities(Box::leak(Box::new(
                            crate::engine_capabilities::test_table_with_shared(f.game().ss)
                                .with_pool(engines.slot()),
                        )))
                        .with_shared(&crate::services::Services {
                            tick_counter: crate::test_tables::const_default0,
                            ..crate::test_tables::SHARED
                        })
                        .with_sprite_groups(property_groups),
                )));
                f.leaves = Box::leak(Box::new(Leaves {
                    vehicle: Box::leak(Box::new(crate::vehicle::VehicleServices {
                        engine_pool: engines.slot(),
                        newgrf: cache_resolver,
                        show_newgrf_vehicle_error: length_error,
                        ..VEHICLE
                    })),
                    ..*f.leaves
                }));
                let front = VehicleRef::of(f.record);
                let part = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
                    std::ptr::null_mut(),
                    VehicleType::VEH_ROAD,
                ));
                tables::link(front, part);
                // SAFETY: The fixture's live front record.
                unsafe { (*f.record).first = f.record };
                front.set_engine_type(crate::engine_type::EngineID::from_base(0));
                part.set_engine_type(crate::engine_type::EngineID::from_base(9));
                let mut update = |answers, same_length| {
                    ANSWERS.set(answers);
                    let v = f.part();
                    f.game().road_veh_update_cache(v, same_length);
                    (
                        (
                            front.gcache().cached_veh_length(),
                            part.gcache().cached_veh_length(),
                            front.gcache().cached_total_length(),
                        ),
                        front.cached_max_speed(),
                        LENGTH_ERRORS.take(),
                    )
                };
                assert_eq!(
                    update([FAILED, 9, FAILED], true),
                    ((6, 1, 7), 99, vec![0, 9])
                );
                assert_eq!(reports(), [(0x11, 9)]);
                assert_eq!(update([0, 3, 20], false), ((8, 5, 13), 80, vec![]));
                assert_eq!(update([0, 3, 20], true), ((8, 5, 13), 80, vec![]));
                assert_eq!(update([0, 7, 20], true), ((8, 1, 9), 80, vec![9]));
                // An engine that is logged, of a file whose bug was shown, reports nothing.
                let config = crate::newgrf_config::get_grf_config(PART_FILE, u32::MAX);
                // SAFETY: The live config that `with_config` made.
                unsafe {
                    let bugs = &mut (*config).grf_bugs;
                    *bugs = bugs.set(crate::newgrf_config::GRFBug::VehLength);
                }
                assert_eq!(update([0, 3, 20], true), ((8, 5, 13), 80, vec![]));
                let bug = |grfid| {
                    (
                        GamelogActionType::GLAT_GRFBUG,
                        vec![LoggedChange::GRFBug(LoggedChangeGRFBug {
                            data: 0,
                            grfid,
                            bug: crate::newgrf_config::GRFBug::VehLength,
                        })],
                    )
                };
                assert_eq!(
                    crate::gamelog::tests::logged(),
                    [bug(0x5241_4231), bug(PART_FILE)]
                );
                crate::gamelog::tests::clear();
                assert_eq!(reports(), []);
                assert_eq!(
                    [front, part].map(VehicleRef::cached_cargo_age_period),
                    [29, 31]
                );
                assert_eq!(
                    [front, part].map(|v| v.gcache().first_engine().base()),
                    [u16::MAX, 0]
                );
            },
        );
    }

    /// `RoadVehicle::GetCurrentMaxSpeed` of a front and one part behind it, over both
    /// acceleration models, every state of each part, the visibility of each and the part's
    /// direction, against the original's loop: the reversal test reads the front's state for
    /// every part and ends the loop, a later curve replaces the limit instead of lowering it,
    /// and only a visible part in the wormhole takes the bridge's.
    #[test]
    #[expect(unsafe_code, reason = "stores to the front's ground cache")]
    fn current_max_speed_follows_the_original_loop_over_every_state() {
        const BRIDGE_TYPE: u8 = 9;
        const WORMHOLE: u8 = RoadVehicleStates::RVSB_WORMHOLE.to_underlying();
        thread_local! {
            static MODEL: Cell<u8> = const { Cell::new(0) };
        }
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let bridge = crate::bridge::bridge_spec(u32::from(BRIDGE_TYPE));
        let bridge_speed = bridge.speed();
        bridge.set_speed(37);
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        // A bridge head: the bridge bit of `m5`, and the type in bits 2 to 5 of `m6`.
        map.set_tile_type(TILE, crate::tile_type::TileType::MP_TUNNELBRIDGE);
        map.set_m5(TILE, 1 << 7);
        map.set_m6(TILE, BRIDGE_TYPE << 2);
        let settings = crate::settings_type::SettingAddresses {
            roadveh_acceleration_model: MODEL.with(Cell::as_ptr).cast_const(),
            ..crate::settings_type::SettingAddresses::NULL
        };
        let map = map.with_shared(|shared| shared.settings = &raw const settings);
        let mut f = Fixture::new(LOCAL, map.shared());
        let front = f.part();
        let mut g = Fixture::new(LOCAL, map.shared());
        let part = g.part();
        tables::link(front.v, part.v);
        let vehstatus = |hidden| {
            if hidden {
                VehStates::from_element(VehState::Hidden)
            } else {
                VehStates::from_base(0)
            }
        };
        for (model, state) in (0..2).flat_map(|m| (0..=u8::MAX).map(move |s| (m, s))) {
            MODEL.set(model);
            front.set_state(state);
            // `uint16_t` members, spread over their range by the two states.
            let order = u16::from(state) * 257;
            crate::orders::current_order(front.v).set_max_speed(order);
            for part_state in 0..=u8::MAX {
                part.set_state(part_state);
                let track = u16::from(part_state) * 257;
                // SAFETY: The front's live ground owner.
                unsafe { (*front.v.ground()).cache.cached_max_track_speed = track };
                for case in 0..8_u8 {
                    let hidden = [case & 1 != 0, case & 2 != 0];
                    let direction = case >> 2;
                    front.v.set_vehstatus(vehstatus(hidden[0]));
                    part.v.set_vehstatus(vehstatus(hidden[1]));
                    front.v.set_direction(Direction::DIR_NE);
                    part.v.set_direction(Direction::from_underlying(direction));

                    let track = i32::from(track);
                    let mut expected = track;
                    for (state_of_part, hidden, direction) in
                        [(state, hidden[0], 1), (part_state, hidden[1], direction)]
                    {
                        if model == 1 {
                            // `IsReversingRoadTrackdir` of the front's state.
                            if state <= 0x0F && state & 7 >= 6 {
                                expected = track / 2;
                                break;
                            } else if direction & 1 == 0 {
                                expected = track * 3 / 4;
                            }
                        }
                        if state_of_part == WORMHOLE && !hidden {
                            expected = expected.min(37 * 2);
                        }
                    }
                    assert_eq!(
                        super::super::current_max_speed(map.shared(), front.v),
                        expected.min(i32::from(order) * 2),
                        "model {model}, states {state} and {part_state}, case {case}"
                    );
                }
            }
        }
        bridge.set_speed(bridge_speed);
    }
}
