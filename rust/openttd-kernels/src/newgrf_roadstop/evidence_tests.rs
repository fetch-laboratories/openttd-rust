/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The random triggers and the spec slots of `newgrf_roadstop.cpp`, over a fixture map and
//! station. The expected values are the assertions that the road stop resolver case of
//! `tools/simulation/stations.py` made of the original.
#![deny(unsafe_code)]
use super::*;
use crate::base_station_base::RoadStopTileData;
use crate::direction_type::DiagDirection;
use crate::map_func::fixture::TestMap;
use crate::newgrf_spritegroup::fixture::{callback_result, deterministic, randomized, store};
use crate::newgrf_spritegroup::{
    RandomizedSpriteGroupCompareMode, SpriteGroup, get_register, set_register,
};
use crate::newgrf_station::evidence_tests::{Tables, draws, file, seed};
use crate::station_map::MakeRoadStop;
use crate::station_type::{RoadStopType, StationFacilities, StationFacility, StationID};
use crate::test_kit::{TestStations, leak};

const OWNER: crate::company_type::CompanyID = crate::company_type::CompanyID::from_base(0);
const STATION: StationID = StationID::from_base(3);
/// The station's two bus bays.
const TILES: [TileIndex; 2] = [TileIndex::from_base(650), TileIndex::from_base(655)];

/// The station with two custom bays on the map, its spec list empty, and the tables.
struct Stops {
    map: TestMap,
    st: *mut BaseStation,
    _masks: crate::type_registry::DefaultRoadTypeMasks,
    _tables: Tables,
}

impl Stops {
    fn new() -> Self {
        let (pool, st) = TestStations::one(STATION, |st| {
            crate::base_station_base::add_facilities(
                st,
                StationFacilities::from_element(StationFacility::BusStop),
            );
        });
        let map = TestMap::new(6, 6).with_shared(|s| s.station_pool = pool);
        let (tables, _) = Tables::install(map.shared());
        let masks = crate::type_registry::DefaultRoadTypeMasks::new();
        map.with_world(|world| {
            for tile in TILES {
                world.make_road_stop(
                    tile,
                    MakeRoadStop {
                        o: OWNER,
                        sid: STATION,
                        rst: RoadStopType::Bus,
                        road_rt: RoadType::ROADTYPE_ROAD,
                        tram_rt: RoadType::INVALID_ROADTYPE,
                        d: DiagDirection::DIAGDIR_NE,
                    },
                );
            }
        });
        Self {
            map,
            st,
            _masks: masks,
            _tables: tables,
        }
    }
    /// Point both tiles at the spec slot `index`, or at none for 0.
    fn use_slot(&self, index: u8) {
        self.map.with_world(|world| {
            for tile in TILES {
                world.set_custom_road_stop_spec_index(tile, index);
            }
        });
    }
}

/// A leaked spec of `local_id` over the test's file, whose default group is `group` and whose
/// random triggers name cargoes 0 and 1.
fn spec(local_id: u16, group: *const SpriteGroup) -> *const RoadStopSpec {
    let mut spec = RoadStopSpec {
        cargo_triggers: CargoTypes::from_base(0b11),
        ..RoadStopSpec::DEFAULT
    };
    spec.grf_prop.grffile = file(8).cast();
    spec.grf_prop.grfid = 0x602;
    spec.grf_prop.local_id = local_id;
    spec.animation.triggers =
        StationAnimationTriggers::from_element(StationAnimationTrigger::Built);
    crate::engine::bindings::GrfPropsRef(&raw mut spec.grf_prop)
        .set_sprite_group(CargoGRFFileProps::SG_DEFAULT, group);
    leak(spec)
}

/// `TriggerRoadStopRandomisation` resolves without `CBID_RANDOM_TRIGGER`, so a random group
/// never reseeds: nothing is drawn, no random bit changes and the trigger keeps waiting, while
/// the group sees it in variable 0x5F and no callback in 0x0C. A cargo trigger resolves for every
/// custom tile and a vehicle's for its own. Without a cached cargo, or for one the specs do not
/// name, the trigger does not even wait. `CargoTaken` waits but resolves nothing until every
/// cargo that the spec names is gone.
#[test]
fn a_random_trigger_waits_without_a_reseed() {
    use StationRandomTrigger as Trigger;
    let stops = Stops::new();
    let st = stops.st;
    let random = randomized(
        RandomizedSpriteGroupCompareMode::RSG_CMP_ANY,
        0xFF,
        18,
        callback_result(1),
    );
    let mut adjusts = store(0x5F, 0, 0x105).to_vec();
    adjusts.extend(store(0x0C, 0, 0x106));
    let group = deterministic(VarSpriteGroupScope::VSG_SCOPE_SELF, adjusts, Some(random));
    assign_spec_to_road_stop(spec(256, group), st, 1);
    stops.use_slot(1);
    for tile in TILES {
        crate::base_station_base::custom_roadstop_tile_data(st).push(RoadStopTileData {
            tile,
            random_bits: 0x69,
            animation_frame: 0,
        });
    }
    let run = |trigger, cargo| {
        crate::base_station_base::set_waiting_random_triggers(st, StationRandomTriggers::EMPTY);
        crate::base_station_base::set_random_bits(st, 0xA55A);
        set_register(0x105, -1);
        set_register(0x106, -1);
        seed([0x602, 0x48]);
        trigger_road_stop_randomisation(st, TILES[0], trigger, cargo);
        assert_eq!(draws(), 0, "{trigger:?}");
        assert_eq!(crate::base_station_base::random_bits(st), 0xA55A);
        for tile in TILES {
            let bits = crate::base_station_base::get_road_stop_random_bits(st, tile);
            assert_eq!(bits, 0x69);
        }
        (
            crate::base_station_base::waiting_random_triggers(st).base(),
            get_register(0x105) & 0xFF,
            get_register(0x106),
        )
    };
    let (any, first) = (CargoType::INVALID_CARGO, CargoType::from_base(0));
    for (trigger, cargo, bit) in [
        (Trigger::NewCargo, first, 1),
        (Trigger::CargoTaken, first, 2),
        (Trigger::VehicleArrives, any, 4),
        (Trigger::VehicleDeparts, any, 8),
        (Trigger::VehicleLoads, any, 16),
    ] {
        assert_eq!(run(trigger, cargo), (bit, i32::from(bit), 0), "{trigger:?}");
    }
    assert_eq!(
        run(Trigger::NewCargo, CargoType::from_base(2)),
        (0, 0xFF, -1)
    );
    crate::base_station_base::set_cached_roadstop_cargo_triggers(st, CargoTypes::from_base(0));
    assert_eq!(run(Trigger::VehicleArrives, any), (0, 0xFF, -1));
    road_stop_update_cached_triggers(st);
    let waiting = CargoType::from_base(1);
    crate::station_service::fixture::store_cargo(st, waiting, 1, StationID::Invalid);
    assert_eq!(run(Trigger::CargoTaken, first), (2, 0xFF, -1));
    crate::station_service::fixture::clear_cargo(st, waiting);
}

/// `AllocateSpecToRoadStop`, `AssignSpecToRoadStop` and `DeallocateSpecFromRoadStop`: no spec is
/// slot 0 and a station to come gives slot 1; a spec keeps its slot; the first free slot is the
/// next, and the slot of a missing `NewGRF` is not free; 63 used slots leave none. A slot is freed
/// once no tile uses it, and the list then shrinks to its last used slot, or to nothing with the
/// cached triggers.
#[test]
fn spec_slots_are_reused_and_shrink_as_the_original() {
    let stops = Stops::new();
    let st = stops.st;
    let list = crate::base_station_base::roadstop_speclist(st);
    let specs = [0, 1, 2, 3].map(|id| spec(256 + id, ptr::null()));
    let missing = SpecMapping {
        spec: ptr::null(),
        grfid: 0x0DEA_D410,
        localidx: 0,
    };
    let allocate = |n: usize| allocate_spec_to_road_stop(specs[n], st);
    assert_eq!(allocate_spec_to_road_stop(ptr::null(), st), Some(0));
    assert_eq!(
        allocate_spec_to_road_stop(specs[0], ptr::null_mut()),
        Some(1)
    );
    assign_spec_to_road_stop(ptr::null(), st, 0);
    assert_eq!((list.size(), allocate(0)), (0, Some(1)));

    assign_spec_to_road_stop(specs[0], st, 1);
    let slot = list.get(1);
    assert_eq!(
        (slot.spec, slot.grfid, slot.localidx),
        (specs[0], 0x602, 256)
    );
    let cached = |st| {
        (
            crate::base_station_base::cached_roadstop_anim_triggers(st)
                .test(StationAnimationTrigger::Built),
            crate::base_station_base::cached_roadstop_cargo_triggers(st),
        )
    };
    assert_eq!(cached(st), (true, CargoTypes::from_base(0b11)));

    // A tile's use of a slot keeps it; slot 0 is never freed.
    crate::base_station_base::custom_roadstop_tile_data(st).push(RoadStopTileData {
        tile: TILES[0],
        random_bits: 0,
        animation_frame: 0,
    });
    stops.use_slot(1);
    deallocate_spec_from_road_stop(st, 0);
    deallocate_spec_from_road_stop(st, 1);
    assert_eq!((list.size(), allocate(0)), (2, Some(1)));

    // Slot 3 belongs to a missing NewGRF, and slot 2 is a hole.
    list.resize(4, SpecMapping::NONE);
    list.set(3, missing);
    assert_eq!(allocate(2), Some(2));
    assign_spec_to_road_stop(specs[2], st, 2);
    assert_eq!((allocate(2), allocate(3)), (Some(2), Some(4)));
    deallocate_spec_from_road_stop(st, 2);
    assert_eq!((list.size(), allocate(3)), (4, Some(2)));
    // The first slot that holds a spec wins.
    assign_spec_to_road_stop(specs[2], st, 4);
    assert_eq!(allocate(2), Some(4));
    assign_spec_to_road_stop(specs[2], st, 2);
    assert_eq!(allocate(2), Some(2));
    deallocate_spec_from_road_stop(st, 2);
    deallocate_spec_from_road_stop(st, 4);
    assert_eq!(list.size(), 4);

    for index in list.size()..63 {
        list.resize(index + 1, SpecMapping::NONE);
        list.set(index, missing);
    }
    list.set(2, missing);
    assert_eq!((allocate(0), allocate(3)), (Some(1), None));
    for index in (2..63).rev() {
        deallocate_spec_from_road_stop(st, index);
    }
    assert_eq!(list.size(), 2);
    stops.use_slot(0);
    deallocate_spec_from_road_stop(st, 1);
    assert_eq!(
        (list.size(), cached(st)),
        (0, (false, CargoTypes::from_base(0)))
    );
}
