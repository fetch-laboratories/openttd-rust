/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `GetRailTileArea`, the animation and random triggers over it and the slope callback of
//! `newgrf_station.cpp`, over a fixture map and station whose Action 2 groups the production
//! resolver evaluates. The expected areas, draws and bits are the assertions that the retired
//! `station-spatial-console.hpp` and `station-resolver-console.hpp` made of the original.
#![deny(unsafe_code)]
use super::*;
use crate::base_station_base::SpecMapping;
use crate::engine::bindings::GrfPropsRef;
use crate::map_func::fixture::TestMap;
use crate::newgrf_spritegroup::fixture::sprite_groups;
use crate::newgrf_spritegroup::test_groups::{
    adjust, calculated, callback, randomized, randomized_by, read, resolved, store,
};
use crate::newgrf_spritegroup::{
    DeterministicSpriteGroupAdjustOperation as Operation, RandomizedSpriteGroupCompareMode,
    get_register,
};
use crate::rail::RailTypeInfo;
use crate::rail_type::RailType;
use crate::random_func::Randomizer;
use crate::station_type::{
    StationAnimationTriggers, StationFacilities, StationFacility, StationID,
};
use crate::test_kit::{FixtureGuard, TestStations, leak};
use std::cell::{Cell, RefCell};
use std::sync::{MutexGuard, PoisonError};

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// `_random`.
    static RANDOM: RefCell<Randomizer> = const { RefCell::new(Randomizer { state: [0; 2] }) };
    /// The draws since [`seed`].
    static DRAWS: Cell<u32> = const { Cell::new(0) };
}
extern "C" fn random(_: *mut c_void) -> u32 {
    DRAWS.set(DRAWS.get() + 1);
    RANDOM.with_borrow_mut(Randomizer::next)
}
/// `_random.state = state`.
pub(crate) fn seed(state: [u32; 2]) {
    DRAWS.set(0);
    RANDOM.set(Randomizer { state });
}
/// `_random.state`.
pub(crate) fn state() -> [u32; 2] {
    RANDOM.with_borrow(|random| random.state)
}
/// The draws since the last [`seed`].
pub(crate) fn draws() -> u32 {
    DRAWS.get()
}

extern "C" fn rail_type_info(rt: RailType) -> *const RailTypeInfo {
    ptr::without_provenance(usize::from(rt.to_underlying()) + 1)
}
/// Each rail type is compatible with itself alone.
extern "C" fn compatible_railtypes(rti: *const RailTypeInfo) -> u64 {
    1 << (rti.addr() - 1)
}

/// The station, road stop and animation tables over one shared table, installed until dropped
/// under the locks of the process-wide state that the resolver and the triggers change.
pub(crate) struct Tables {
    previous: (
        *const Services,
        *const crate::newgrf_roadstop::Services,
        *const crate::animated_tile::Services,
    ),
    _temp_store: FixtureGuard,
    _lock: MutexGuard<'static, ()>,
}

impl Tables {
    /// Install the tables over `shared` completed with the test's `_random` and the sprite
    /// group evaluator; returns the completed table too.
    pub(crate) fn install(shared: &Shared) -> (Self, &'static Shared) {
        let lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let temp_store = crate::newgrf_spritegroup::temp_store_lock();
        let shared: &'static Shared = leak(Shared {
            random,
            sprite_groups,
            mark_dirty: crate::test_tables::noop1,
            rail_type_info,
            rail_type_compatible_railtypes: compatible_railtypes,
            ..*shared
        });
        let tables = Self {
            previous: (
                REGISTRY.exchange(leak(Services {
                    shared,
                    ..Services::cargo_fixture(ptr::null())
                })),
                crate::newgrf_roadstop::exchange(leak(crate::newgrf_roadstop::Services {
                    shared,
                    ..crate::test_tables::ROAD_STOPS
                })),
                crate::animated_tile::exchange(leak(crate::animated_tile::Services {
                    shared,
                    ..crate::test_tables::ANIMATION
                })),
            ),
            _temp_store: temp_store,
            _lock: lock,
        };
        (tables, shared)
    }
}

impl Drop for Tables {
    fn drop(&mut self) {
        REGISTRY.exchange(self.previous.0);
        crate::newgrf_roadstop::exchange(self.previous.1);
        crate::animated_tile::exchange(self.previous.2);
    }
}

/// The station's index, and its owner's.
const STATION: StationID = StationID::from_base(3);
const OWNER: crate::company_type::CompanyID = crate::company_type::CompanyID::from_base(0);
/// The cargo that the spec's triggers name.
const CARGO: CargoType = CargoType::from_base(0);

/// A station of two platforms of three tiles along `axis` from (10, 10).
struct Rail {
    map: TestMap,
    shared: &'static Shared,
    st: *mut BaseStation,
    axis: Axis,
    _tables: Tables,
}

impl Rail {
    fn new(axis: Axis) -> Self {
        let mut stations = TestStations::new();
        let st = stations.add(STATION, |st| {
            base_station_base::add_facilities(
                st,
                StationFacilities::from_element(StationFacility::Train),
            );
        });
        let stations = leak(stations);
        let map = TestMap::new(6, 6).with_shared(|s| s.station_pool = stations.slot());
        let start = TileIndex::from_base(10 * 64 + 10);
        let (w, h) = if axis == Axis::AXIS_X { (3, 2) } else { (2, 3) };
        base_station_base::set_train_station(st, TileArea::new(start, w, h));
        let (tables, shared) = Tables::install(map.shared());
        let rail = Self {
            map,
            shared,
            st,
            axis,
            _tables: tables,
        };
        rail.map.with_world(|world| {
            for tile in rail.tiles() {
                world.make_rail_station(tile, OWNER, STATION, axis, 0, RailType::RAILTYPE_RAIL);
            }
        });
        rail
    }
    fn start(&self) -> TileIndex {
        base_station_base::train_station(self.st).tile
    }
    /// The first platform's tile `n`.
    fn platform(&self, n: i32) -> TileIndex {
        self.start() + self.shared.map().offs_by_axis(self.axis) * n
    }
    fn tiles(&self) -> Vec<TileIndex> {
        base_station_base::train_station(self.st)
            .tiles(self.shared.map())
            .collect()
    }
    /// Block the last tile of the first platform, or open it.
    fn block(&self, blocked: bool) {
        self.map
            .with_world(|world| world.set_station_tile_blocked(self.platform(2), blocked));
    }
    /// Give every tile the custom spec `spec`, whose file is empty and of version 8.
    fn assign(&self, spec: StationSpec) {
        base_station_base::set_cached_anim_triggers(self.st, spec.animation.triggers);
        base_station_base::set_cached_cargo_triggers(self.st, spec.cargo_triggers);
        let list = base_station_base::speclist(self.st);
        list.resize(2, SpecMapping::NONE);
        list.set_spec(1, leak(spec));
        self.map.with_world(|world| {
            for tile in self.tiles() {
                world.set_custom_station_spec_index(tile, 1);
            }
        });
    }
    /// The random bits of every tile.
    fn random_bits(&self) -> Vec<u8> {
        self.map.with_world(|world| {
            self.tiles()
                .into_iter()
                .map(|tile| world.get_station_tile_random_bits(tile))
                .collect()
        })
    }
    /// Clear every tile's and the station's random bits, and the waiting triggers.
    fn clear(&self) {
        self.map.with_world(|world| {
            for tile in self.tiles() {
                world.set_station_tile_random_bits(tile, 0);
            }
        });
        base_station_base::set_random_bits(self.st, 0);
        base_station_base::set_waiting_random_triggers(self.st, StationRandomTriggers::EMPTY);
    }
}

/// A spec over `file` whose default group is `group` and whose random triggers name `cargoes`.
fn spec_with(
    file: *const crate::newgrf::GRFFile,
    group: *const SpriteGroup,
    cargoes: CargoTypes,
) -> StationSpec {
    let mut spec = StationSpec {
        cargo_triggers: cargoes,
        ..StationSpec::DEFAULT
    };
    spec.grf_prop.grffile = file.cast();
    GrfPropsRef(&raw mut spec.grf_prop).set_sprite_group(CargoGRFFileProps::SG_DEFAULT, group);
    spec
}

/// A leaked file of version `version`.
pub(crate) fn file(version: u8) -> *const crate::newgrf::GRFFile {
    leak(crate::newgrf::GRFFile {
        grfid: 0x602,
        grf_version: version,
        ..crate::newgrf::GRFFile::new()
    })
}

/// The set of `cargo` alone.
fn cargo_set(cargo: CargoType) -> CargoTypes {
    let mut set = CargoTypes::from_base(0);
    set.set_bit(cargo);
    set
}

/// An area's tile, width and height.
fn parts(area: TileArea) -> (TileIndex, u16, u16) {
    (area.tile, area.w, area.h)
}

/// `GetRailTileArea`: the tile alone; the platform on both sides of the tile up to a blocked
/// one; the whole station, blocked tiles too, and a waypoint's area without a tile.
#[test]
fn rail_areas_cover_the_tile_its_platform_or_the_station() {
    for axis in [Axis::AXIS_X, Axis::AXIS_Y] {
        let rail = Rail::new(axis);
        let along = |tile, length| match axis {
            Axis::AXIS_X => (tile, length, 1),
            _ => (tile, 1, length),
        };
        let area = |kind| {
            parts(get_rail_tile_area(
                rail.shared,
                rail.st,
                rail.platform(1),
                kind,
            ))
        };
        for (blocked, length) in [(false, 3), (true, 2)] {
            rail.block(blocked);
            assert_eq!(area(TriggerArea::TA_TILE), along(rail.platform(1), 1));
            assert_eq!(area(TriggerArea::TA_PLATFORM), along(rail.start(), length));
            assert_eq!(
                area(TriggerArea::TA_WHOLE),
                parts(base_station_base::train_station(rail.st))
            );
        }
    }
    let one = TileArea::new(TileIndex::from_base(77), 1, 1);
    let (_, waypoint) = TestStations::one(STATION, |st| {
        base_station_base::add_facilities(
            st,
            StationFacilities::from_element(StationFacility::Waypoint),
        );
        base_station_base::set_train_station(st, one);
    });
    let shared = &crate::test_tables::SHARED;
    let area = get_rail_tile_area(
        shared,
        waypoint,
        TileIndex::INVALID_TILE,
        TriggerArea::TA_WHOLE,
    );
    assert_eq!(parts(area), parts(one));
}

/// `TriggerStationAnimation`: one draw for the station, then one for each covered tile in the
/// area's order, whose low bits the callback gets in variable 0x10 and answers as the frame. The
/// trigger is variable 0x18. Each trigger covers the tile, its platform up to a blocked tile or
/// the whole station; the other tiles keep their frame.
#[test]
fn an_animation_trigger_draws_once_for_each_covered_tile() {
    use StationAnimationTrigger as Trigger;
    const FRAME: u8 = 0x80;
    let rail = Rail::new(Axis::AXIS_X);
    let mut adjusts = [read(0x18, 0), store(0x100)].to_vec();
    adjusts.push(adjust(Operation::DSGA_OP_RST, 0x10, 0, 0x7F));
    let group = calculated(VarSpriteGroupScope::VSG_SCOPE_SELF, adjusts, ptr::null());
    let platform = |n: usize| n < 3;
    let tile = std::array::from_fn(|n| n == 1);
    let open = std::array::from_fn(platform);
    let blocked = std::array::from_fn(|n| platform(n) && n != 2);
    let cases: [(Trigger, bool, [bool; 6]); 10] = [
        (Trigger::Built, false, tile),
        (Trigger::TileLoop, false, tile),
        (Trigger::VehicleArrives, false, open),
        (Trigger::VehicleArrives, true, blocked),
        (Trigger::VehicleDeparts, true, blocked),
        (Trigger::VehicleLoads, true, blocked),
        (Trigger::PathReservation, true, blocked),
        (Trigger::NewCargo, true, [true; 6]),
        (Trigger::CargoTaken, true, [true; 6]),
        (Trigger::AcceptanceTick, true, [true; 6]),
    ];
    for (trigger, blocked, covered) in cases {
        rail.block(blocked);
        let mut spec = spec_with(file(8), group, cargo_set(CARGO));
        spec.animation.triggers = StationAnimationTriggers::from_element(trigger);
        rail.assign(spec);
        rail.map.with_world(|world| {
            for tile in rail.tiles() {
                world.set_animation_frame(tile, FRAME);
            }
        });
        seed([0x602, 0x48]);
        let mut expected = Randomizer {
            state: [0x602, 0x48],
        };
        expected.next();
        let frames: Vec<u8> = covered
            .map(|covered| {
                if covered {
                    u8::try_from(expected.next() & 0x7F).expect("seven bits")
                } else {
                    FRAME
                }
            })
            .to_vec();
        trigger_station_animation(rail.st, rail.platform(1), trigger, CargoType::INVALID_CARGO);
        let found: Vec<u8> = rail.map.with_world(|world| {
            rail.tiles()
                .into_iter()
                .map(|tile| world.get_animation_frame(tile))
                .collect()
        });
        assert_eq!(found, frames, "{trigger:?}, blocked {blocked}");
        assert_eq!(state(), expected.state, "{trigger:?}, blocked {blocked}");
        assert_eq!(get_register(0x100), i32::from(trigger.to_underlying()));
        for tile in rail.tiles() {
            crate::animated_tile::delete_animated_tile(tile, true);
        }
    }
}

/// One random trigger of a cleared station: the group, the spec's cargoes, the trigger and its
/// cargo, and what the original leaves.
struct Randomisation {
    what: &'static str,
    group: *const SpriteGroup,
    cargoes: CargoTypes,
    trigger: StationRandomTrigger,
    cargo: CargoType,
    /// The random bits each covered tile takes from its draw, or none where it draws nothing.
    tile_bits: Option<u8>,
    covered: [bool; 6],
    /// The random bits the station takes from the last draw; 0 where it draws none.
    station_bits: u16,
    /// The triggers that still wait.
    waiting: StationRandomTriggers,
}

impl Randomisation {
    /// Run the trigger on `rail`, cleared but for `waiting`.
    fn check(&self, rail: &Rail, waiting: StationRandomTriggers) {
        const SEED: [u32; 2] = [0x602, 0x48];
        rail.assign(spec_with(file(8), self.group, self.cargoes));
        rail.clear();
        base_station_base::set_waiting_random_triggers(rail.st, waiting);
        seed(SEED);
        let mut expected = Randomizer { state: SEED };
        let bits: Vec<u8> = self
            .covered
            .into_iter()
            .map(|covered| match self.tile_bits {
                Some(mask) if covered => {
                    u8::try_from(expected.next() & u32::from(mask)).expect("the mask's bits")
                }
                _ => 0,
            })
            .collect();
        let station = if self.station_bits == 0 {
            0
        } else {
            u16::try_from(expected.next() & u32::from(self.station_bits)).expect("the mask's bits")
        };
        trigger_station_randomisation(rail.st, rail.platform(1), self.trigger, self.cargo);
        assert_eq!(rail.random_bits(), bits, "{}: tiles", self.what);
        assert_eq!(
            base_station_base::random_bits(rail.st),
            station,
            "{}: station",
            self.what
        );
        assert_eq!(state(), expected.state, "{}: draws", self.what);
        assert_eq!(
            base_station_base::waiting_random_triggers(rail.st).base(),
            self.waiting.base(),
            "{}: waiting",
            self.what
        );
    }
}

impl Randomisation {
    /// `NewCargo` of [`CARGO`] over the whole station, whose tiles reseed their lowest bit.
    fn new_cargo(answer: *const SpriteGroup) -> Self {
        Self {
            what: "tile bits over the station",
            group: randomized(1, 16, &[answer; 2]),
            cargoes: cargo_set(CARGO),
            trigger: StationRandomTrigger::NewCargo,
            cargo: CARGO,
            tile_bits: Some(1),
            covered: [true; 6],
            station_bits: 0,
            waiting: StationRandomTriggers::EMPTY,
        }
    }
}

/// `TriggerStationRandomisation`: each covered tile whose group reseeds draws once in the area's
/// order, for the station's bits alone too, and the station draws once more only if its own bits
/// change. A used trigger stops waiting and an unused one waits. Nested groups reseed together. A
/// cargo the station's specs do not name does nothing.
#[test]
fn a_random_trigger_reseeds_the_covered_tiles_then_the_station() {
    use StationRandomTrigger as Trigger;
    let rail = Rail::new(Axis::AXIS_Y);
    rail.block(true);
    let none = StationRandomTriggers::EMPTY;
    let set = StationRandomTriggers::from_element;
    let answer = callback(0x400);
    let lower = randomized(1, 0, &[answer; 2]);
    let nested = randomized(1, 0, &[randomized(1, 16, &[answer; 2]); 2]);
    // Two platforms side by side: the first is the even tiles, and its last is blocked.
    let platform = [true, false, true, false, false, false];
    let base = Randomisation::new_cargo(answer);
    base.check(&rail, none);
    for (what, trigger) in [
        ("arrival over the platform", Trigger::VehicleArrives),
        ("departure over the platform", Trigger::VehicleDeparts),
        ("loading over the platform", Trigger::VehicleLoads),
        ("reservation over the platform", Trigger::PathReservation),
    ] {
        Randomisation {
            what,
            group: randomized(set(trigger).base(), 16, &[answer; 2]),
            trigger,
            cargo: CargoType::INVALID_CARGO,
            covered: platform,
            ..base
        }
        .check(&rail, none);
    }
    Randomisation {
        what: "station bits alone",
        group: lower,
        tile_bits: Some(0),
        station_bits: 1,
        ..base
    }
    .check(&rail, none);
    Randomisation {
        what: "nested groups",
        group: nested,
        cargo: CargoType::INVALID_CARGO,
        station_bits: 1,
        ..base
    }
    .check(&rail, none);
    Randomisation {
        what: "a trigger the group does not name",
        group: lower,
        trigger: Trigger::VehicleDeparts,
        tile_bits: None,
        waiting: set(Trigger::VehicleDeparts),
        ..base
    }
    .check(&rail, none);
    Randomisation {
        what: "a cargo no spec names",
        cargo: CargoType::from_base(1),
        tile_bits: None,
        ..base
    }
    .check(&rail, none);
    Randomisation {
        what: "no cargo named at all",
        cargoes: CargoTypes::from_base(0),
        cargo: CargoType::INVALID_CARGO,
        tile_bits: None,
        ..base
    }
    .check(&rail, none);
}

/// `RSG_CMP_ALL` takes a trigger that waited with the new one. `CargoTaken` reseeds a spec only
/// once every cargo it names is gone.
#[test]
fn a_random_trigger_waits_for_the_others_and_for_the_last_cargo() {
    use RandomizedSpriteGroupCompareMode as Compare;
    use StationRandomTrigger as Trigger;
    let rail = Rail::new(Axis::AXIS_Y);
    rail.block(true);
    let none = StationRandomTriggers::EMPTY;
    let set = StationRandomTriggers::from_element;
    let answer = callback(0x400);
    let both = randomized_by(Compare::RSG_CMP_ALL, 0b11, 0, &[answer; 2]);
    let taken = randomized(0b10, 17, &[answer; 2]);
    let base = Randomisation::new_cargo(answer);
    Randomisation {
        what: "all, with one of two triggers",
        group: both,
        tile_bits: None,
        waiting: set(Trigger::NewCargo),
        ..base
    }
    .check(&rail, none);
    Randomisation {
        what: "all, with the other one waiting",
        group: both,
        tile_bits: Some(0),
        station_bits: 1,
        ..base
    }
    .check(&rail, set(Trigger::CargoTaken));
    let last = CargoType::from_base(63);
    Randomisation {
        what: "the last of an absent cargo taken",
        group: taken,
        cargoes: cargo_set(last),
        trigger: Trigger::CargoTaken,
        cargo: last,
        tile_bits: Some(2),
        ..base
    }
    .check(&rail, none);
    crate::station_service::fixture::store_cargo(rail.st, CARGO, 1, StationID::Invalid);
    Randomisation {
        what: "cargo taken while some waits",
        group: taken,
        trigger: Trigger::CargoTaken,
        tile_bits: None,
        waiting: set(Trigger::CargoTaken),
        ..base
    }
    .check(&rail, none);
    crate::station_service::fixture::clear_cargo(rail.st, CARGO);
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// The callback results that reached `GetErrorMessageFromLocationCallbackResult`.
    static LOCATION: RefCell<Vec<(u16, StringID)>> = const { RefCell::new(Vec::new()) };
}
extern "C" fn location_result(
    _: *mut CommandCost,
    cb_res: u16,
    _: *const i32,
    registers: usize,
    _: *const crate::newgrf::GRFFile,
    default_error: StringID,
) {
    assert_eq!(registers, 16);
    LOCATION.with_borrow_mut(|results| results.push((cb_res, default_error)));
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    leak(crate::station_cmd::CommandServicesTable {
        cost: &crate::test_kit::FAKE_COMMAND_COSTS,
        ..crate::test_tables::STATION_COMMANDS
    })
}

/// `PerformStationTileSlopeCheck`: the callback gets the slope with the west and east corners
/// exchanged for a station along Y, the tracks, the platform length and the tile's place in the
/// station. Variable 0x67 exists without a station and exchanges the corners for the axis too. A
/// failed callback is a success; another result chooses the error, with its bit 10
/// inverted for a file before version 8.
#[test]
fn the_slope_callback_gets_the_slope_and_chooses_the_error() {
    let north = TileIndex::from_base(10 * 64 + 10);
    let tile = TileIndex::from_base(12 * 64 + 11);
    let mut map = TestMap::new(6, 6).with_shared(|s| {
        s.station_commands = station_commands;
        s.settings = leak(crate::settings_type::SettingAddresses {
            landscape: leak(0_u8),
            ..crate::settings_type::SettingAddresses::NULL
        });
        s.get_error_message_from_location_callback_result = location_result;
    });
    // The west corner is up: `SLOPE_W`.
    map.set_height(TileIndex::from_base(tile.base() + 1), 1);
    let (_tables, _) = Tables::install(map.shared());
    let mut adjusts = [read(0x10, 0), store(0x100)].to_vec();
    adjusts.extend([read(0x18, 0), store(0x101)]);
    adjusts.extend([read(0x67, 0), store(0x102)]);
    // The land information of a flat-based clear tile is its slope alone.
    for (axis, slope, place, land) in [
        (Axis::AXIS_X, 0x11, 0x0203_0201, 1),
        (Axis::AXIS_Y, 0x14, 0x0203_0102, 4),
    ] {
        for (version, answer, result) in [
            (6, 0x400, Some(0)),
            (7, 0x400, Some(0)),
            (8, 0x400, Some(0x400)),
            (6, 0x401, Some(1)),
            (7, 0x401, Some(1)),
            (8, 0x401, Some(0x401)),
            (6, CALLBACK_FAILED, None),
            (8, CALLBACK_FAILED, None),
        ] {
            let group = resolved(
                VarSpriteGroupScope::VSG_SCOPE_SELF,
                adjusts.clone(),
                callback(answer),
            );
            let spec = spec_with(file(version), group, CargoTypes::from_base(0));
            let cost = crate::test_kit::FakeCost::new();
            perform_station_tile_slope_check(
                cost.as_ptr(),
                north,
                tile,
                &raw const spec,
                axis,
                3,
                2,
            );
            let expected: Vec<_> = result
                .map(|result| (result, STR_ERROR_LAND_SLOPED_IN_WRONG_DIRECTION))
                .into_iter()
                .collect();
            assert_eq!(LOCATION.take(), expected, "version {version}, {answer:#x}");
            assert!(cost.state().succeeded());
            assert_eq!(
                [0x100, 0x101, 0x102].map(get_register),
                [slope, place, land]
            );
        }
    }
}
