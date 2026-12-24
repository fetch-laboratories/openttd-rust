/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The animation triggers of rail stations, road stops and airports, and the triggers of a
//! track reservation, over a sprite group that records each callback. The expected visits and
//! draws are those of `newgrf_station.cpp`, `newgrf_roadstop.cpp`, `newgrf_airporttiles.cpp`
//! and `pbs.cpp`.
use crate::animated_tile_map::AnimatedTileState;
use crate::base_station_base::{self, BaseStation, RoadStopTileData, SpecMapping};
use crate::cargo_type::{CargoType, CargoTypes};
use crate::direction_type::{Axis, DiagDirection};
use crate::engine::bindings::CargoGrfPropsSpec;
use crate::map_func::fixture::TestMap;
use crate::newgrf::GRFFile;
use crate::newgrf_airport::{AirportTileSpec, trigger_airport_animation};
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_commons::{CargoGRFFileProps, StandardSpriteGroup};
use crate::newgrf_roadstop::{RoadStopSpec, animate_road_stop_tile, trigger_road_stop_animation};
use crate::newgrf_spritegroup::{
    ResolverObject, ResolverResult, ResultValue, ScopeClass, SpriteGroup, native_group,
};
use crate::newgrf_station::{StationSpec, trigger_station_animation};
use crate::rail_type::RailType;
use crate::road_type::RoadType;
use crate::station_map::{MakeRoadStop, StationGfx};
use crate::station_type::{
    AirportAnimationTrigger, AirportAnimationTriggers, RoadStopType, StationAnimationTrigger,
    StationAnimationTriggers, StationID, StationRandomTrigger, StationRandomTriggers,
};
use crate::test_kit::{TestStations, leak};
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::water_map::WaterClass;
use std::cell::{Cell, RefCell};

const STATION: StationID = StationID::from_base(3);
const OTHER: StationID = StationID::from_base(4);
const CARGO: CargoType = CargoType::from_base(0);
const OWNER: crate::company_type::Owner = crate::company_type::CompanyID::from_base(0);

/// The tile at `x`, `y` of the 64 by 64 test map.
const fn at(x: u32, y: u32) -> TileIndex {
    TileIndex::from_base(y * 64 + x)
}

/// A callback's tile and its first and second parameters, or a tile marked dirty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Callback(CallbackID, TileIndex, u32, u32),
    Randomise(TileIndex, StationRandomTriggers),
    Dirty(TileIndex),
}
#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static DRAWS: Cell<u32> = const { Cell::new(0) };
    /// The spec whose triggers the next callback clears.
    static CLEAR: Cell<Clear> = const { Cell::new(Clear::Nothing) };
}
#[derive(Clone, Copy)]
enum Clear {
    Nothing,
    Station(*mut StationSpec),
    RoadStop(*mut RoadStopSpec),
    Airport,
}
/// `Random`: the number of the draw, in both halves.
extern "C" fn random(_: *mut std::ffi::c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    DRAWS.get() * 0x1_0001
}
extern "C" fn dirty(tile: u32) {
    EVENTS.with_borrow_mut(|e| e.push(Event::Dirty(TileIndex::from_base(tile))));
}
/// Record the callback, clear the triggers [`CLEAR`] names, and change nothing (`0xFD`).
#[expect(
    unsafe_code,
    reason = "reads the record being resolved, and writes the test's own spec"
)]
unsafe extern "C" fn answer(_: *const SpriteGroup, ro: *mut ResolverObject) -> ResultValue {
    // SAFETY: The evaluator's live record, whose self scope is of the class it names; the
    // specs are the test's, and no Rust reference to them is live during a callback.
    unsafe {
        let scope = (*ro).scopes.self_scope;
        let tile = match scope.scope_class {
            ScopeClass::STATION => (*scope.data.station).tile,
            ScopeClass::ROAD_STOP => (*scope.data.roadstop).tile,
            ScopeClass::AIRPORT_TILE => (*scope.data.airport_tile).tile,
            _ => panic!("a scope of another feature"),
        };
        let event = if (*ro).callback == CallbackID::CBID_RANDOM_TRIGGER {
            let waiting = u8::try_from((*ro).waiting_random_triggers).expect("a station's");
            Event::Randomise(tile, StationRandomTriggers::from_base(waiting))
        } else {
            let (param1, param2) = ((*ro).callback_param1, (*ro).callback_param2);
            Event::Callback((*ro).callback, tile, param1, param2)
        };
        EVENTS.with_borrow_mut(|e| e.push(event));
        match CLEAR.get() {
            Clear::Nothing => {}
            Clear::Station(spec) => (*spec).animation.triggers = StationAnimationTriggers::EMPTY,
            Clear::RoadStop(spec) => (*spec).animation.triggers = StationAnimationTriggers::EMPTY,
            Clear::Airport => {
                let spec = (*scope.data.airport_tile).ats.cast_mut();
                (*spec).animation.triggers = AirportAnimationTriggers::EMPTY;
            }
        }
    }
    ResolverResult::CallbackResult(0xFD).into()
}

/// Run `f` over a map and a station pool with every resolver's table installed; the lock
/// serializes the process-wide registries, which are restored after it.
#[expect(unsafe_code, reason = "exchanges the station table under the lock")]
fn run(stations: &TestStations, f: impl FnOnce(&TestMap)) {
    let _guard = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let groups = leak(crate::newgrf_spritegroup::native_table(answer));
    #[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
    thread_local! {
        static GROUPS: Cell<*const crate::newgrf_spritegroup::Services> =
            const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
        GROUPS.get()
    }
    extern "C" fn rail_type_info(_: RailType) -> *const crate::rail::RailTypeInfo {
        std::ptr::dangling()
    }
    extern "C" fn one_rail_type(_: *const crate::rail::RailTypeInfo) -> u64 {
        1
    }
    GROUPS.set(groups);
    let map = TestMap::new(6, 6).with_shared(|s| {
        s.random = random;
        s.mark_dirty = dirty;
        s.sprite_groups = sprite_groups;
        s.station_pool = stations.slot();
        s.rail_type_info = rail_type_info;
        s.rail_type_compatible_railtypes = one_rail_type;
    });
    let map = map.with_movement();
    let _masks = crate::test_kit::RoadTypeMasks::install();
    let shared = leak(*map.shared());
    // SAFETY: The leaked tables outlive their installation, and the lock is held.
    let station = unsafe {
        crate::newgrf_station::openttd_rust_station_resolver_exchange(leak(
            crate::newgrf_station::Services::with_shared(shared),
        ))
    };
    let road_stop = crate::newgrf_roadstop::exchange(leak(crate::newgrf_roadstop::Services {
        shared,
        ..crate::test_tables::ROAD_STOPS
    }));
    let airport =
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));
    let animation = crate::animated_tile::exchange(leak(crate::animated_tile::Services {
        shared,
        ..crate::test_tables::ANIMATION
    }));
    CLEAR.set(Clear::Nothing);
    EVENTS.take();
    f(&map);
    crate::animated_tile::initialize_animated_tiles();
    crate::animated_tile::exchange(animation);
    crate::newgrf_airport::exchange(airport);
    crate::newgrf_roadstop::exchange(road_stop);
    // SAFETY: As above.
    unsafe { crate::newgrf_station::openttd_rust_station_resolver_exchange(station) };
}

/// A file whose local ID for cargo 0 is 37.
fn file() -> &'static GRFFile {
    let mut file = GRFFile::new();
    file.grf_version = 8;
    file.cargo_map[0] = 37;
    leak(file)
}
/// `f`'s callbacks and dirty marks, and how often it drew.
fn observe(f: impl FnOnce()) -> (Vec<Event>, u32) {
    EVENTS.take();
    DRAWS.set(0);
    f();
    (EVENTS.take(), DRAWS.get())
}
/// The visits of `tiles` by a station trigger: the first draw's low half goes to every tile,
/// above a draw of its own. The cargo's local ID is shifted out of the original's `uint8_t`.
fn visits(tiles: &[TileIndex], callback: CallbackID, trigger: u8) -> (Vec<Event>, u32) {
    let mut draw = 1;
    let events = tiles
        .iter()
        .map(|&tile| {
            draw += 1;
            Event::Callback(callback, tile, 1 << 16 | draw, u32::from(trigger))
        })
        .collect();
    (events, draw)
}

const STATION_TRIGGERS: [StationAnimationTrigger; 9] = [
    StationAnimationTrigger::Built,
    StationAnimationTrigger::NewCargo,
    StationAnimationTrigger::CargoTaken,
    StationAnimationTrigger::VehicleArrives,
    StationAnimationTrigger::VehicleDeparts,
    StationAnimationTrigger::VehicleLoads,
    StationAnimationTrigger::AcceptanceTick,
    StationAnimationTrigger::TileLoop,
    StationAnimationTrigger::PathReservation,
];
/// Which tiles a trigger reaches (`newgrf_station.cpp`'s `tas`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Area {
    Tile,
    Platform,
    Whole,
}
const AREAS: [Area; 9] = [
    Area::Tile,
    Area::Whole,
    Area::Whole,
    Area::Platform,
    Area::Platform,
    Area::Platform,
    Area::Whole,
    Area::Tile,
    Area::Platform,
];

/// Station 3 with two platforms of three tiles at (20, 20), all of one custom spec but
/// (21, 20), which is not custom, and (22, 21), which is station 4's.
#[expect(unsafe_code, reason = "a handle over the test's own spec")]
fn rail_station() -> (TestStations, *mut BaseStation, *mut StationSpec) {
    let spec: *mut StationSpec = Box::into_raw(Box::new(StationSpec::DEFAULT));
    // SAFETY: The fresh leaked spec is exclusive to this test.
    unsafe {
        (*spec).grf_prop.grffile = std::ptr::from_ref(file()).cast_mut().cast();
    }
    StationSpec::grf_prop_of(spec).set_sprite_group(CargoGRFFileProps::SG_DEFAULT, native_group());
    let mut stations = TestStations::new();
    let st = stations.add(STATION, |st| {
        base_station_base::set_train_station(st, TileArea::new(at(20, 20), 3, 2));
        let list = base_station_base::speclist(st);
        list.push(SpecMapping::NONE);
        list.push(SpecMapping {
            spec: spec.cast_const(),
            ..SpecMapping::NONE
        });
    });
    stations.add(OTHER, |_| {});
    (stations, st, spec)
}
fn build_rail_station(map: &TestMap) {
    map.with_world(|w| {
        for (x, y) in [(20, 20), (21, 20), (22, 20), (20, 21), (21, 21), (22, 21)] {
            let station = if (x, y) == (22, 21) { OTHER } else { STATION };
            let rail = RailType::RAILTYPE_RAIL;
            w.make_rail_station(at(x, y), OWNER, station, Axis::AXIS_X, 0, rail);
            w.set_custom_station_spec_index(at(x, y), u8::from((x, y) != (21, 20)));
        }
    });
}

/// `TriggerStationAnimation`: each trigger visits its area in map order, the custom tiles of
/// the station only. An empty cached mask ends it before the first draw; a spec that does not
/// listen, or stops listening in a callback, is passed without another.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec between calls")]
fn station_triggers_visit_the_custom_tiles_of_their_area() {
    let (stations, st, spec) = rail_station();
    run(&stations, |map| {
        build_rail_station(map);
        let callback = CallbackID::CBID_STATION_ANIMATION_TRIGGER;
        for (trigger, area) in STATION_TRIGGERS.into_iter().zip(AREAS) {
            let raw = trigger.to_underlying();
            let mask = StationAnimationTriggers::from_element(trigger);
            let fire = |tile| observe(|| trigger_station_animation(st, tile, trigger, CARGO));
            // SAFETY: The test's own spec, which nothing borrows between calls.
            let listen = |triggers| unsafe { (*spec).animation.triggers = triggers };

            listen(mask);
            base_station_base::set_cached_anim_triggers(st, StationAnimationTriggers::EMPTY);
            assert_eq!(fire(at(20, 20)), (vec![], 0), "{raw}");

            base_station_base::set_cached_anim_triggers(st, mask);
            listen(StationAnimationTriggers::EMPTY);
            assert_eq!(fire(at(20, 20)), (vec![], 1), "{raw}");

            listen(mask);
            let all = [at(20, 20), at(22, 20), at(20, 21), at(21, 21)];
            let (first, second, plain): (&[_], &[_], &[_]) = match area {
                Area::Tile => (&[at(20, 20)], &[at(21, 21)], &[]),
                Area::Platform => (
                    &[at(20, 20), at(22, 20)],
                    &[at(20, 21), at(21, 21)],
                    &[at(20, 20), at(22, 20)],
                ),
                Area::Whole => (&all, &all, &all),
            };
            assert_eq!(fire(at(20, 20)), visits(first, callback, raw), "{raw}");
            assert_eq!(fire(at(21, 21)), visits(second, callback, raw), "{raw}");
            assert_eq!(fire(at(21, 20)), visits(plain, callback, raw), "{raw}");
            // A tile of another station has no platform or tile here.
            if area == Area::Tile {
                assert_eq!(fire(at(22, 21)), (vec![], 1), "{raw}");
            }

            CLEAR.set(Clear::Station(spec));
            assert_eq!(
                fire(at(20, 20)),
                visits(&first[..1], callback, raw),
                "{raw}"
            );
            CLEAR.set(Clear::Nothing);
        }
    });
}

/// `TriggerRoadStopAnimation`: the cargo and acceptance triggers visit the station's custom
/// tiles in the order of its tile data, every other trigger the given tile. The masks and the
/// draws follow the rail station's rules.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec between calls")]
fn road_stop_triggers_visit_the_tile_data_in_order() {
    let (stations, st, spec) = road_stops();
    run(&stations, |map| {
        build_road_stops(map);
        for tile in [at(12, 10), at(11, 10), at(10, 10)] {
            base_station_base::custom_roadstop_tile_data(st).push(RoadStopTileData {
                tile,
                random_bits: 19,
                animation_frame: 0,
            });
        }
        let callback = CallbackID::CBID_STATION_ANIMATION_TRIGGER;
        for (trigger, area) in STATION_TRIGGERS.into_iter().zip(AREAS) {
            let raw = trigger.to_underlying();
            let mask = StationAnimationTriggers::from_element(trigger);
            let fire = |tile| observe(|| trigger_road_stop_animation(st, tile, trigger, CARGO));
            // SAFETY: The test's own spec, which nothing borrows between calls.
            let listen = |triggers| unsafe { (*spec).animation.triggers = triggers };

            listen(mask);
            base_station_base::set_cached_roadstop_anim_triggers(
                st,
                StationAnimationTriggers::EMPTY,
            );
            assert_eq!(fire(at(10, 10)), (vec![], 0), "{raw}");

            base_station_base::set_cached_roadstop_anim_triggers(st, mask);
            listen(StationAnimationTriggers::EMPTY);
            assert_eq!(fire(at(10, 10)), (vec![], 1), "{raw}");

            listen(mask);
            // (11, 10) has tile data but no spec.
            let (custom, plain): (&[_], &[_]) = if area == Area::Whole {
                (&[at(12, 10), at(10, 10)], &[at(12, 10), at(10, 10)])
            } else {
                (&[at(10, 10)], &[])
            };
            assert_eq!(fire(at(10, 10)), visits(custom, callback, raw), "{raw}");
            assert_eq!(fire(at(11, 10)), visits(plain, callback, raw), "{raw}");

            CLEAR.set(Clear::RoadStop(spec));
            assert_eq!(
                fire(at(10, 10)),
                visits(&custom[..1], callback, raw),
                "{raw}"
            );
            CLEAR.set(Clear::Nothing);
        }
    });
}

/// Station 3's bus stops at (10, 10), (11, 10) and (12, 10), of one custom spec but the
/// second, without tile data.
#[expect(unsafe_code, reason = "a handle over the test's own spec")]
fn road_stops() -> (TestStations, *mut BaseStation, *mut RoadStopSpec) {
    let spec: *mut RoadStopSpec = Box::into_raw(Box::new(RoadStopSpec::DEFAULT));
    // SAFETY: The fresh leaked spec is exclusive to this test.
    unsafe {
        (*spec).grf_prop.grffile = std::ptr::from_ref(file()).cast_mut().cast();
    }
    RoadStopSpec::grf_prop_of(spec).set_sprite_group(CargoGRFFileProps::SG_DEFAULT, native_group());
    let mut stations = TestStations::new();
    let st = stations.add(STATION, |st| {
        let list = base_station_base::roadstop_speclist(st);
        list.push(SpecMapping::NONE);
        list.push(SpecMapping {
            spec: spec.cast_const(),
            ..SpecMapping::NONE
        });
    });
    (stations, st, spec)
}
fn build_road_stops(map: &TestMap) {
    map.with_world(|w| {
        for x in 10..=12 {
            w.make_road_stop(
                at(x, 10),
                MakeRoadStop {
                    o: OWNER,
                    sid: STATION,
                    rst: RoadStopType::Bus,
                    road_rt: RoadType::ROADTYPE_ROAD,
                    tram_rt: RoadType::INVALID_ROADTYPE,
                    d: DiagDirection::DIAGDIR_NE,
                },
            );
            w.set_custom_road_stop_spec_index(at(x, 10), u8::from(x != 11));
        }
    });
}

/// A road stop without tile data shows frame 0. Its first step adds an entry with no random
/// bits, also when the frame stays 0, but only another frame redraws the tile.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec between calls")]
fn a_road_stop_without_tile_data_gains_an_entry_at_its_first_step() {
    extern "C" fn tick() -> u64 {
        0
    }
    let (stations, st, spec) = road_stops();
    run(&stations, |map| {
        build_road_stops(map);
        let shared = leak(crate::services::Services {
            tick_counter: tick,
            ..*map.shared()
        });
        let table = leak(crate::animated_tile::Services {
            shared,
            ..crate::test_tables::ANIMATION
        });
        let previous = crate::animated_tile::exchange(table);
        let tile = at(10, 10);
        let data = base_station_base::custom_roadstop_tile_data(st);
        for (frames, state) in [
            (0, AnimatedTileState::Deleted),
            (3, AnimatedTileState::Animated),
        ] {
            // SAFETY: The test's own spec, which nothing borrows between calls.
            unsafe {
                (*spec).animation.frames = frames;
                (*spec).animation.speed = 0;
            }
            map.with_world(|w| w.set_animated_tile_state(tile, AnimatedTileState::Animated));
            assert_eq!(
                base_station_base::get_road_stop_animation_frame(st, tile),
                0
            );
            let (events, _) = observe(|| animate_road_stop_tile(tile));
            assert_eq!(map.with_world(|w| w.get_animated_tile_state(tile)), state);
            let (dirty, frame) = if frames == 0 {
                (vec![], 0)
            } else {
                (vec![Event::Dirty(tile)], 1)
            };
            assert_eq!((events, data.size()), (dirty, 1));
            let entry = data.get(0);
            assert_eq!(
                (entry.tile, entry.random_bits, entry.animation_frame),
                (tile, 0, frame)
            );
        }
        crate::animated_tile::exchange(previous);
    });
}

/// `TriggerAirportAnimation`: a station without an airport draws nothing and answers false.
/// Tiles outside the airport and tiles without a file are passed; a tile that does not listen
/// makes the answer false; the first draw serves the first listener, and each listener's own
/// draw replaces the low half for the next, whose high half `SB` ors it into as well.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's own spec slots")]
fn airport_triggers_visit_the_listening_tiles() {
    let trigger = AirportAnimationTrigger::NewCargo;
    let mask = AirportAnimationTriggers::from_element(trigger);
    let mut stations = TestStations::new();
    let st = stations.add(STATION, |_| {});
    stations.add(OTHER, |_| {});
    run(&stations, |map| {
        let _specs = crate::newgrf_airport::fixture::Specs::install();
        // SAFETY: The fixture's slots, which nothing else reaches under its lock.
        unsafe {
            let airport = crate::newgrf_airport::AirportSpec::slot(0);
            (*airport).grf_prop.override_id =
                u16::from(crate::airport::AirportTypes::AT_INVALID.to_underlying());
        }
        let set = |gfx: u8, listens: bool, has_file: bool| {
            // SAFETY: As above.
            unsafe {
                let spec = AirportTileSpec::get(StationGfx::from_base(gfx));
                (*spec).grf_prop.override_id = crate::airport::INVALID_AIRPORTTILE;
                (*spec).grf_prop.props.grffile = if has_file {
                    std::ptr::from_ref(file()).cast_mut().cast()
                } else {
                    std::ptr::null_mut()
                };
                (*spec)
                    .grf_prop
                    .props
                    .set_sprite_group(StandardSpriteGroup::Default, native_group());
                (*spec).animation.triggers = if listens {
                    mask
                } else {
                    AirportAnimationTriggers::EMPTY
                };
            }
        };
        map.with_world(|w| {
            for (x, station, gfx) in [
                (30, STATION, 0),
                (31, OTHER, 1),
                (32, STATION, 1),
                (33, STATION, 2),
            ] {
                w.make_airport(at(x, 30), OWNER, station, gfx, WaterClass::Invalid);
            }
        });
        let mut answer = false;
        let mut fire = || {
            let seen = observe(|| answer = trigger_airport_animation(st, trigger, CARGO));
            (seen.0, seen.1, answer)
        };
        let visited = |tiles: &[TileIndex]| {
            tiles
                .iter()
                .zip(1..)
                .map(|(&tile, draw)| {
                    let callback = CallbackID::CBID_AIRPTILE_ANIMATION_TRIGGER;
                    let param2 = u32::from(trigger.to_underlying());
                    let high: u32 = (1..=draw).fold(0, |high, draw| high | draw);
                    Event::Callback(callback, tile, high << 16 | draw, param2)
                })
                .collect::<Vec<_>>()
        };
        for gfx in 0..3 {
            set(gfx, true, true);
        }
        let area = |tile, w| {
            crate::station_base::Airport::set_area(st, TileArea::new(tile, w, 1));
        };
        area(TileIndex::INVALID_TILE, 0);
        assert_eq!(fire(), (vec![], 0, false));

        area(at(30, 30), 4);
        let all = [at(30, 30), at(32, 30), at(33, 30)];
        assert_eq!(fire(), (visited(&all), 4, true));

        set(0, true, false);
        assert_eq!(fire(), (visited(&all[1..]), 3, true));
        set(1, false, true);
        assert_eq!(fire(), (visited(&all[2..]), 2, false));
        for gfx in 0..3 {
            set(gfx, true, false);
        }
        assert_eq!(fire(), (vec![], 1, true));

        // One spec on two tiles: the callback on the first stops the second.
        set(1, true, true);
        map.with_world(|w| w.set_station_gfx(at(33, 30), StationGfx::from_base(1)));
        CLEAR.set(Clear::Airport);
        assert_eq!(fire(), (visited(&all[1..2]), 2, false));
        CLEAR.set(Clear::Nothing);
    });
}

/// `TryReserveRailTrack` on a free station tile reserves it, then triggers the platform's
/// randomisation and after it its animation, and marks the tile dirty last. Without
/// `trigger_stations` it only marks the tile, and a reserved tile changes nothing.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec")]
fn reserving_a_station_tile_randomises_before_it_animates() {
    let (stations, st, spec) = rail_station();
    run(&stations, |map| {
        build_rail_station(map);
        let trigger = StationAnimationTrigger::PathReservation;
        let mask = StationAnimationTriggers::from_element(trigger);
        // SAFETY: The test's own spec, which nothing borrows.
        unsafe { (*spec).animation.triggers = mask };
        base_station_base::set_cached_anim_triggers(st, mask);
        base_station_base::set_cached_cargo_triggers(st, CargoTypes::from_base(1));
        let services = crate::pbs::PbsServices {
            shared: map.shared(),
            show_reservation: crate::test_tables::const_false0,
            assertions: true,
            ..crate::test_tables::PBS
        };
        let pbs = crate::pbs::Pbs(&services);
        let track = crate::track_type::Track::TRACK_X;
        let tile = at(20, 20);
        let reserve = |trigger_stations| {
            let mut reserved = false;
            let seen =
                observe(|| reserved = pbs.try_reserve_rail_track(tile, track, trigger_stations));
            assert!(map.with_world(|w| w.has_station_reservation(tile)));
            (reserved, seen.0, seen.1)
        };
        assert_eq!(reserve(false), (true, vec![Event::Dirty(tile)], 0));
        assert_eq!(reserve(true), (false, vec![], 0));

        pbs.unreserve_rail_track(tile, track);
        let platform = [tile, at(22, 20)];
        let waiting = StationRandomTriggers::from_element(StationRandomTrigger::PathReservation);
        let mut wanted: Vec<_> = platform
            .iter()
            .map(|&tile| Event::Randomise(tile, waiting))
            .collect();
        let callback = CallbackID::CBID_STATION_ANIMATION_TRIGGER;
        let (animated, draws) = visits(&platform, callback, trigger.to_underlying());
        wanted.extend(animated);
        wanted.push(Event::Dirty(tile));
        assert_eq!(reserve(true), (true, wanted, draws));
    });
}
