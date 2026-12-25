/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The animation step of each tile type's own specification, the animation triggers of rail
//! stations, road stops and airports, and the triggers of a track reservation, over a sprite
//! group that records each callback. The expected callbacks and draws are those of
//! `newgrf_house.cpp`, `newgrf_industrytiles.cpp`, `newgrf_object.cpp`, `newgrf_station.cpp`,
//! `newgrf_roadstop.cpp`, `newgrf_airporttiles.cpp` and `pbs.cpp`.
use crate::animated_tile_map::AnimatedTileState;
use crate::base_station_base::{self, BaseStation, RoadStopTileData, SpecMapping};
use crate::cargo_type::{CargoType, CargoTypes};
use crate::direction_type::{Axis, DiagDirection};
use crate::engine::bindings::CargoGrfPropsSpec;
use crate::house::{HouseExtraFlags, HouseSpec, NEW_HOUSE_OFFSET};
use crate::industry_type::IndustryGfx;
use crate::industrytype::{EMPTY_TILE, get_industry_tile_spec};
use crate::map_func::fixture::TestMap;
use crate::newgrf::GRFFile;
use crate::newgrf_airport::{AirportTileSpec, trigger_airport_animation};
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::{
    AirportTileCallbackMasks, CallbackID, HouseCallbackMasks, ObjectCallbackMasks,
    RoadStopCallbackMasks, StationCallbackMasks,
};
use crate::newgrf_commons::{CargoGRFFileProps, StandardSpriteGroup};
use crate::newgrf_object::{ObjectFlags, ObjectSpec};
use crate::newgrf_roadstop::{
    RoadStopSpec, RoadStopSpecFlags, animate_road_stop_tile, trigger_road_stop_animation,
};
use crate::newgrf_spritegroup::{
    ResolverObject, ResolverResult, ResultValue, ScopeClass, SpriteGroup, native_group,
};
use crate::newgrf_station::{StationSpec, StationSpecFlags, trigger_station_animation};
use crate::object_type::ObjectType;
use crate::rail_type::RailType;
use crate::random_func::{Randomizer, testing::GAME};
use crate::road_type::RoadType;
use crate::station_map::{MakeRoadStop, StationGfx};
use crate::station_type::{
    AirportAnimationTrigger, AirportAnimationTriggers, RoadStopType, StationAnimationTrigger,
    StationAnimationTriggers, StationID, StationRandomTrigger, StationRandomTriggers,
};
use crate::test_kit::{TestStations, leak};
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::town_map::MakeHouseTile;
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
extern "C" fn dirty(tile: u32) {
    EVENTS.with_borrow_mut(|e| e.push(Event::Dirty(TileIndex::from_base(tile))));
}
/// The tick of every step: a speed of 2 lets it through, a speed of 3 does not.
extern "C" fn tick() -> u64 {
    4
}
/// Record the callback and clear the triggers [`CLEAR`] names. A speed callback answers 2, a
/// next-frame callback 9, and any other changes nothing (`0xFD`).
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
            ScopeClass::HOUSE => (*scope.data.house).tile(),
            ScopeClass::INDUSTRY_TILE => TileIndex::from_base((*scope.data.industry).tile),
            ScopeClass::OBJECT => (*scope.data.object).tile,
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
        ResolverResult::CallbackResult(match (*ro).callback {
            CallbackID::CBID_HOUSE_ANIMATION_SPEED
            | CallbackID::CBID_INDTILE_ANIMATION_SPEED
            | CallbackID::CBID_STATION_ANIMATION_SPEED
            | CallbackID::CBID_AIRPTILE_ANIMATION_SPEED
            | CallbackID::CBID_OBJECT_ANIMATION_SPEED => 2,
            CallbackID::CBID_HOUSE_ANIMATION_NEXT_FRAME
            | CallbackID::CBID_INDTILE_ANIMATION_NEXT_FRAME
            | CallbackID::CBID_STATION_ANIMATION_NEXT_FRAME
            | CallbackID::CBID_AIRPTILE_ANIMATION_NEXT_FRAME
            | CallbackID::CBID_OBJECT_ANIMATION_NEXT_FRAME => 9,
            _ => 0xFD,
        })
        .into()
    }
}

/// The animation table over `shared`, with the town and industry tables it hands on.
fn animation_table(shared: &'static crate::services::Services) -> crate::animated_tile::Services {
    let resolver = leak(crate::industry::resolver::ResolverServices {
        shared,
        ..crate::test_tables::INDUSTRY_RESOLVER
    });
    crate::animated_tile::Services {
        industries: leak(crate::industry::Services {
            resolver,
            shared,
            ..crate::industry::Services::TEST_TABLE
        }),
        industry_tiles: leak(crate::industry::tile::TileServices {
            shared,
            ..crate::test_tables::INDUSTRY_TILES
        }),
        shared,
        town: leak(crate::town::Leaves {
            shared,
            houses: leak(crate::town::house::HouseServices {
                commands: std::ptr::null(),
                cost: std::ptr::null(),
                place_houses: crate::test_tables::unreachable0,
                scale_cargo: crate::test_tables::unreachable1,
            }),
            ..crate::test_tables::TOWN_LEAVES
        }),
    }
}

/// Run `f` over a map and a station pool with every resolver's table installed in
/// the process-wide registries, which are restored after it.
fn run(stations: &TestStations, f: impl FnOnce(&TestMap)) {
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
        s.mark_dirty = dirty;
        s.tick_counter = tick;
        s.sprite_groups = sprite_groups;
        s.station_pool = stations.slot();
        s.rail_type_info = rail_type_info;
        s.rail_type_compatible_railtypes = one_rail_type;
    });
    let map = map.with_movement();
    let _masks = crate::test_kit::RoadTypeMasks::install();
    let shared = leak(*map.shared());
    let station =
        crate::newgrf_station::exchange(leak(crate::newgrf_station::Services::with_shared(shared)));
    let road_stop = crate::newgrf_roadstop::exchange(leak(crate::newgrf_roadstop::Services {
        shared,
        ..crate::test_tables::ROAD_STOPS
    }));
    let airport =
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));
    let house = crate::town::resolver::exchange(leak(crate::town::resolver::town_scope_table(
        std::ptr::null(),
        shared,
    )));
    let objects = crate::objects::install(leak(crate::objects::ObjectServices {
        shared,
        ..crate::test_tables::OBJECTS
    }));
    let animation = crate::animated_tile::exchange(leak(animation_table(shared)));
    CLEAR.set(Clear::Nothing);
    EVENTS.take();
    f(&map);
    crate::animated_tile::initialize_animated_tiles();
    crate::animated_tile::exchange(animation);
    crate::objects::install(objects);
    crate::town::resolver::exchange(house);
    crate::newgrf_airport::exchange(airport);
    crate::newgrf_roadstop::exchange(road_stop);
    crate::newgrf_station::exchange(station);
}

/// A file whose local ID for cargo 0 is 37.
fn file() -> &'static GRFFile {
    let mut file = GRFFile::new();
    file.grf_version = 8;
    file.cargo_map[0] = 37;
    leak(file)
}
/// The seed of `_random` for each observation.
const SEED: u32 = 0x1234;
/// `f`'s callbacks and dirty marks, and how often it drew.
fn observe(f: impl FnOnce()) -> (Vec<Event>, u32) {
    EVENTS.take();
    GAME.seed(SEED);
    f();
    (EVENTS.take(), GAME.taken())
}
/// The visits of `tiles` by a station trigger: the first draw's low half goes to every tile,
/// above a draw of its own. The cargo's local ID is shifted out of the original's `uint8_t`.
fn visits(tiles: &[TileIndex], callback: CallbackID, trigger: u8) -> (Vec<Event>, u32) {
    let mut random = Randomizer { state: [SEED; 2] };
    let shared = random.next() << 16;
    let events: Vec<_> = tiles
        .iter()
        .map(|&tile| {
            let own = random.next() & 0xFFFF;
            Event::Callback(callback, tile, shared | own, u32::from(trigger))
        })
        .collect();
    let draws = 1 + u32::try_from(events.len()).unwrap();
    (events, draws)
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

/// How a tile type's specification names its two animation callbacks, by the numbers of
/// `newgrf_callbacks.h`, and the bit of its random-bits flag.
struct Names {
    speed: u16,
    next_frame: u16,
    speed_mask: u8,
    next_frame_mask: u8,
    random_flag: u8,
}
/// What a case of [`steps`] writes to the specification.
#[derive(Clone, Copy)]
struct Step {
    callback_mask: u8,
    flags: u16,
    speed: u8,
}
impl Step {
    /// `flags` of a specification that stores them in one byte.
    const fn flags_u8(self) -> u8 {
        self.flags.to_le_bytes()[0]
    }
}
/// The frame a tile starts from, which is its specification's last: a looping animation goes
/// on to frame 0.
const LAST_FRAME: u8 = 5;

/// `AnimateTile` on `tile`, whose specification `write` changes, for each set of the two
/// callbacks, with the random-bits flag alone and with every other flag. The specification's
/// own speed holds the tile back when the speed callback replaces it.
fn steps(map: &TestMap, tile: TileIndex, names: &Names, write: impl Fn(Step)) {
    let of_road_stop = map.with_world(|w| {
        w.is_any_road_stop_tile(tile)
            .then(|| BaseStation::get_by_tile(w, tile))
    });
    let set_frame = |frame| match of_road_stop {
        Some(st) => {
            base_station_base::set_road_stop_animation_frame(st, tile, frame);
        }
        None => map.with_world(|w| w.set_animation_frame(tile, frame)),
    };
    let frame = || match of_road_stop {
        Some(st) => base_station_base::get_road_stop_animation_frame(st, tile),
        None => map.with_world(|w| w.get_animation_frame(tile)),
    };
    let step = || {
        set_frame(LAST_FRAME);
        let (events, draws) = observe(|| {
            map.with_world(|w| {
                crate::animated_tile::animate_tile(crate::animated_tile::services(), w, tile);
            });
        });
        (events, draws, frame())
    };
    let random_flag = 1 << names.random_flag;
    write(Step {
        callback_mask: 0,
        flags: random_flag,
        speed: 3,
    });
    assert_eq!(step(), (vec![], 0, LAST_FRAME), "the closed speed gate");

    for (speed, next_frame, random) in (0..8).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0)) {
        write(Step {
            callback_mask: u8::from(speed) << names.speed_mask
                | u8::from(next_frame) << names.next_frame_mask,
            flags: if random { random_flag } else { !random_flag },
            speed: if speed { 3 } else { 2 },
        });
        let draws = u32::from(next_frame && random);
        let callback =
            |id, param1| Event::Callback(CallbackID::from_underlying(id), tile, param1, 0);
        let mut events = vec![];
        if speed {
            events.push(callback(names.speed, 0));
        }
        if next_frame {
            events.push(callback(
                names.next_frame,
                draws * Randomizer { state: [SEED; 2] }.next(),
            ));
        }
        events.push(Event::Dirty(tile));
        assert_eq!(
            step(),
            (events, draws, if next_frame { 9 } else { 0 }),
            "speed {speed} next frame {next_frame} random {random}"
        );
    }
}

/// `AnimateTile` of a custom rail station tile.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec between calls")]
fn a_station_step_calls_its_own_specification() {
    let (stations, _, spec) = rail_station();
    run(&stations, |map| {
        build_rail_station(map);
        let names = Names {
            speed: 0x142,
            next_frame: 0x141,
            speed_mask: 3,
            next_frame_mask: 2,
            random_flag: 2,
        };
        steps(map, at(20, 20), &names, |step| {
            // SAFETY: The test's own spec, which nothing borrows between calls.
            let spec = unsafe { &mut *spec };
            spec.callback_mask = StationCallbackMasks::from_base(step.callback_mask.into());
            spec.flags = StationSpecFlags::from_base(step.flags_u8());
            spec.animation.speed = step.speed;
            spec.animation.frames = LAST_FRAME;
            spec.animation.status = AnimationStatus::Looping;
        });
    });
}

/// `AnimateTile` of a custom road stop.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec between calls")]
fn a_road_stop_step_calls_its_own_specification() {
    let (stations, _, spec) = road_stops();
    run(&stations, |map| {
        build_road_stops(map);
        let names = Names {
            speed: 0x142,
            next_frame: 0x141,
            speed_mask: 2,
            next_frame_mask: 1,
            random_flag: 0,
        };
        steps(map, at(10, 10), &names, |step| {
            // SAFETY: The test's own spec, which nothing borrows between calls.
            let spec = unsafe { &mut *spec };
            spec.callback_mask = RoadStopCallbackMasks::from_base(step.callback_mask);
            spec.flags = RoadStopSpecFlags::from_base(step.flags_u8());
            spec.animation.speed = step.speed;
            spec.animation.frames = LAST_FRAME;
            spec.animation.status = AnimationStatus::Looping;
        });
    });
}

/// `AnimateTile` of an airport tile.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's own spec slot")]
fn an_airport_step_calls_its_own_specification() {
    let mut stations = TestStations::new();
    stations.add(STATION, |_| {});
    run(&stations, |map| {
        let _specs = crate::newgrf_airport::fixture::Specs::install();
        let tile = at(30, 30);
        map.with_world(|w| w.make_airport(tile, OWNER, STATION, 0, WaterClass::Invalid));
        let names = Names {
            speed: 0x154,
            next_frame: 0x153,
            speed_mask: 1,
            next_frame_mask: 0,
            random_flag: 0,
        };
        steps(map, tile, &names, |step| {
            // SAFETY: The fixture's slot, which nothing else reaches between calls.
            let spec = unsafe { &mut *AirportTileSpec::get(StationGfx::from_base(0)) };
            spec.grf_prop.override_id = crate::airport::INVALID_AIRPORTTILE;
            spec.grf_prop.props.grffile = std::ptr::from_ref(file()).cast_mut().cast();
            let default = StandardSpriteGroup::Default;
            spec.grf_prop
                .props
                .set_sprite_group(default, native_group());
            spec.callback_mask = AirportTileCallbackMasks::from_base(step.callback_mask);
            spec.animation_special_flags = step.flags_u8();
            spec.animation.speed = step.speed;
            spec.animation.frames = LAST_FRAME;
            spec.animation.status = AnimationStatus::Looping;
        });
    });
}

/// `AnimateTile` of a `NewGRF` house.
#[test]
#[expect(unsafe_code, reason = "writes the fixture's own spec")]
fn a_house_step_calls_its_own_specification() {
    let specs = (0..=NEW_HOUSE_OFFSET).map(|_| HouseSpec::EMPTY).collect();
    run(&TestStations::new(), |map| {
        let _specs = crate::house::fixture::Specs::install(specs);
        let towns = crate::town::record::fixture::TestTowns::new();
        towns.add_at(6, |_| {});
        let tile = at(8, 9);
        let house = MakeHouseTile {
            tid: crate::town_type::TownID::from_base(6),
            counter: 0,
            stage: crate::house::TOWN_HOUSE_COMPLETED,
            r#type: NEW_HOUSE_OFFSET,
            random_bits: 0,
            house_protected: false,
        };
        map.with_world(|w| w.make_house_tile(tile, house));
        let names = Names {
            speed: 0x20,
            next_frame: 0x1A,
            speed_mask: 6,
            next_frame_mask: 1,
            random_flag: 3,
        };
        steps(map, tile, &names, |step| {
            // SAFETY: The fixture's spec, which nothing else reaches between calls.
            let spec = unsafe { &mut *HouseSpec::get(NEW_HOUSE_OFFSET) };
            spec.grf_prop.override_id = crate::house::INVALID_HOUSE_ID;
            spec.grf_prop.props.grffile = std::ptr::from_ref(file()).cast_mut().cast();
            let default = StandardSpriteGroup::Default;
            spec.grf_prop
                .props
                .set_sprite_group(default, native_group());
            spec.callback_mask = HouseCallbackMasks::from_base(step.callback_mask.into());
            spec.extra_flags = HouseExtraFlags::from_base(step.flags_u8());
            spec.animation.speed = step.speed;
            spec.animation.frames = LAST_FRAME;
            spec.animation.status = AnimationStatus::Looping;
        });
    });
}

/// `AnimateTile` of a `NewGRF` industry tile.
#[test]
#[expect(unsafe_code, reason = "writes the process-wide tile spec")]
fn an_industry_step_calls_its_own_specification() {
    run(&TestStations::new(), |map| {
        let industries = crate::industry::record::fixture::TestIndustries::new();
        industries.add_at(2, |_| {});
        let (tile, gfx) = (at(40, 7), IndustryGfx::from_base(200));
        let industry = crate::industry_type::IndustryID::from_base(2);
        map.with_world(|w| w.make_industry(tile, industry, gfx, 0, WaterClass::Invalid));
        let names = Names {
            speed: 0x27,
            next_frame: 0x26,
            speed_mask: 1,
            next_frame_mask: 0,
            random_flag: 0,
        };
        steps(map, tile, &names, |step| {
            // SAFETY: The table's slot, which nothing else reaches between calls.
            let spec = unsafe { &mut *get_industry_tile_spec(gfx) };
            spec.grf_prop.override_id = IndustryGfx::INVALID_INDUSTRYTILE.base();
            spec.grf_prop.props.grffile = std::ptr::from_ref(file()).cast_mut().cast();
            let default = StandardSpriteGroup::Default;
            spec.grf_prop
                .props
                .set_sprite_group(default, native_group());
            spec.callback_mask = step.callback_mask;
            spec.special_flags = step.flags_u8();
            spec.animation.speed = step.speed;
            spec.animation.frames = LAST_FRAME;
            spec.animation.status = AnimationStatus::Looping.to_underlying();
        });
        // SAFETY: As above.
        unsafe { *get_industry_tile_spec(gfx) = EMPTY_TILE };
    });
}

/// `AnimateTile` of an object whose specification has the animation flag, bit 6.
#[test]
#[expect(unsafe_code, reason = "writes the process-wide object spec")]
fn an_object_step_calls_its_own_specification() {
    run(&TestStations::new(), |map| {
        crate::newgrf_object::reset_objects();
        let objects = crate::object_base::fixture::TestObjects::new();
        let kind = ObjectType::OBJECT_TRANSMITTER;
        let index = objects.add(|o| o.r#type = kind).index();
        let tile = at(50, 12);
        map.with_world(|w| w.make_object(tile, OWNER, index, WaterClass::Invalid, 0));
        let names = Names {
            speed: 0x15A,
            next_frame: 0x158,
            speed_mask: 2,
            next_frame_mask: 1,
            random_flag: 12,
        };
        steps(map, tile, &names, |step| {
            // SAFETY: The reset table's spec, which nothing else reaches between calls.
            let spec = unsafe { &mut *ObjectSpec::get(kind).cast_mut() };
            spec.grf_prop.grffile = std::ptr::from_ref(file()).cast_mut().cast();
            let default = StandardSpriteGroup::Default;
            spec.grf_prop.set_sprite_group(default, native_group());
            spec.callback_mask = ObjectCallbackMasks::from_base(step.callback_mask);
            spec.flags = ObjectFlags::from_base(step.flags | 1 << 6);
            spec.animation.speed = step.speed;
            spec.animation.frames = LAST_FRAME;
            spec.animation.status = AnimationStatus::Looping;
        });
    });
}

/// A road stop without tile data shows frame 0. Its first step adds an entry with no random
/// bits, also when the frame stays 0, but only another frame redraws the tile.
#[test]
#[expect(unsafe_code, reason = "writes the test's own spec between calls")]
fn a_road_stop_without_tile_data_gains_an_entry_at_its_first_step() {
    let (stations, st, spec) = road_stops();
    run(&stations, |map| {
        build_road_stops(map);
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
        // SAFETY: The fixture's slots, which nothing else reaches in a process with one test.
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
            let mut stream = Randomizer { state: [SEED; 2] };
            let mut high = 0;
            tiles
                .iter()
                .map(|&tile| {
                    let callback = CallbackID::CBID_AIRPTILE_ANIMATION_TRIGGER;
                    let param2 = u32::from(trigger.to_underlying());
                    // `SB` clears the low half alone, so the high halves accumulate.
                    let draw = stream.next();
                    high |= draw & 0xFFFF_0000;
                    Event::Callback(callback, tile, high | draw, param2)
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
