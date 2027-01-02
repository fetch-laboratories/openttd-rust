/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `GenerateStationName`, the road waypoint's part of `TileLoop_Station` and `Station::~Station`
//! over fixture maps, stations and industries. The expected names, ground and deletions are those
//! that the reference game printed for the `owner562` cases of the retired
//! `tools/simulation/station-lifecycle-console.hpp`.
#![deny(unsafe_code)]
use super::*;
use crate::direction_type::Axis;
use crate::industry::record::fixture::TestIndustries;
use crate::industry_type::{IndustryGfx, IndustryID};
use crate::industrytype::{self, IndustryLifeTypes};
use crate::map_func::fixture::TestMap;
use crate::newgrf_station::evidence_tests::Tables;
use crate::road_type::RoadType;
use crate::station_map::MakeDriveThroughRoadStop;
use crate::test_kit::{TestStations, leak};
use crate::test_tables as tt;
use crate::tree_map::{TreeGround, TreeGrowthStage, TreeType};
use crate::water_map::WaterClass;
use std::cell::Cell;
use std::ptr;

const OWNER: CompanyID = CompanyID::from_base(0);

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// The one vehicle.
    static VEHICLES: std::cell::RefCell<crate::test_kit::TestVehicles> =
        std::cell::RefCell::new(crate::test_kit::TestVehicles::new());
}

/// A map of 64 by 64 tiles with one town at `town`, whose stations are `stations`.
struct Site {
    map: TestMap,
    towns: crate::town::record::fixture::TestTowns,
    stations: TestStations,
}
impl Site {
    fn new(town: TileIndex, configure: impl FnOnce(&mut Shared)) -> Self {
        let stations = TestStations::new();
        let map = TestMap::new(6, 6).with_shared(|s| {
            configure(s);
        });
        let towns = crate::town::record::fixture::TestTowns::new();
        towns.add_at(0, |t| t.xy = town);
        crate::town::spatial::rebuild_town_kdtree(map.shared());
        Self {
            map,
            towns,
            stations,
        }
    }
    fn town() -> *mut crate::town::Town {
        crate::town::TOWN_POOL.get(crate::town_type::TownID::from_base(0))
    }
    /// A station of the town at `id`, changed by `edit`.
    fn station(&mut self, id: u16, edit: impl FnOnce(*mut BaseStation)) -> *mut BaseStation {
        self.stations.add(StationID::from_base(id), |st| {
            base_station_base::set_town(st, Self::town());
            base_station_base::set_owner(st, OWNER);
            edit(st);
        })
    }
    /// The map's shared table.
    fn shared(&self) -> &'static Shared {
        leak(Shared {
            ..*self.map.shared()
        })
    }
}
impl Drop for Site {
    fn drop(&mut self) {
        // The tree forgets the town, which the pool then frees.
        crate::town::spatial::remove(self.map.shared(), crate::town_type::TownID::from_base(0));
        let _ = &self.towns;
    }
}

/// Restores the fields that a test changes of the static spec of industry 0.
struct SpecBackup {
    station_name: u32,
    life_type: u8,
}
#[expect(unsafe_code, reason = "the static spec, in a process with one test")]
impl SpecBackup {
    fn set(station_name: StringID, life_type: IndustryLifeTypes) -> Self {
        let spec = industrytype::get_industry_spec(IndustryType::from_base(0));
        // SAFETY: The process runs one test; field-sized accesses.
        unsafe {
            let saved = Self {
                station_name: (*spec).station_name,
                life_type: (*spec).life_type,
            };
            (*spec).station_name = station_name.base();
            (*spec).life_type = life_type.base();
            saved
        }
    }
}
#[expect(unsafe_code, reason = "the static spec, in a process with one test")]
impl Drop for SpecBackup {
    fn drop(&mut self) {
        let spec = industrytype::get_industry_spec(IndustryType::from_base(0));
        // SAFETY: As in `set`.
        unsafe {
            (*spec).station_name = self.station_name;
            (*spec).life_type = self.life_type;
        }
    }
}

/// The default names from `STR_SV_STNAME` on.
fn default_names() -> impl Iterator<Item = StringID> {
    (STR_SV_STNAME.base()..STR_SV_STNAME_FALLBACK.base()).map(StringID::from_base)
}

/// `GenerateStationName` near a town whose own and central names are used: water makes a lakeside
/// near the map's edge, trees woods or, in the tropics, a forest, which counts as woods; tiles of
/// an extractive industry make a mine. An industry that names stations gives its name to the first
/// station of the town, and after that keeps only the names of mines and oil fields from the
/// next. An oil rig has the oil field's name. A town with every name used gives the fallback.
#[test]
fn names_follow_the_surroundings_the_industry_and_the_names_in_use() {
    let at = |x: u32, y: u32| TileIndex::from_base(y * 64 + x);
    let coal = CargoType::from_base(1);
    let _registry = crate::cargo_registry::TestCargoRegistry::new().spec(
        coal.base(),
        crate::cargotype::CargoSpec {
            classes: CargoClasses::from_element(CargoClass::Bulk),
            ..crate::cargotype::CargoSpec::DEFAULT
        },
    );
    let mut site = Site::new(at(60, 60), |_| {});
    for (id, name) in [(0, STR_SV_STNAME), (1, STR_SV_STNAME_CENTRAL)] {
        site.station(id, |st| base_station_base::set_string_id(st, name));
    }
    // Eight tiles around (x, 5): two columns on each side of it, in the rows above and below.
    let around = |x: u32| {
        [x - 2, x - 1, x + 1, x + 2]
            .into_iter()
            .flat_map(move |x| [at(x, 4), at(x, 6)])
    };
    let industries = TestIndustries::new();
    let mine = IndustryID::from_base(0);
    industries.add_at(mine.base(), |ind| {
        ind.r#type = IndustryType::from_base(0);
        ind.produced
            .push(crate::industry::record::ProducedCargo::new(coal));
    });
    site.map.with_world(|world| {
        for tile in around(5) {
            world.make_canal(tile, OWNER, 0, || false);
        }
        for tile in around(25) {
            world.make_tree(
                tile,
                TreeType::TREE_TEMPERATE,
                1,
                TreeGrowthStage::Grown,
                TreeGround::TREE_GROUND_GRASS,
                3,
            );
        }
        for tile in [at(45, 30), at(46, 30)] {
            let gfx = IndustryGfx::from_base(0);
            world.make_industry(tile, mine, gfx, 0, WaterClass::Invalid);
        }
    });
    let s = site.shared();
    let previous = crate::animated_tile::exchange(leak(crate::animated_tile::Services {
        industries: leak(crate::industry::Services {
            shared: s,
            ..crate::industry::Services::TEST_TABLE
        }),
        ..tt::ANIMATION
    }));
    let rail = StationNaming::STATIONNAMING_RAIL;
    let st = site.station(2, |_| {});
    let name = |tile, class| {
        base_station_base::set_indtype(st, IndustryType::IT_INVALID);
        let name = generate_station_name(st, tile, class, s);
        (name, base_station_base::indtype(st))
    };
    let unnamed = |name| (name, IndustryType::IT_INVALID);

    assert_eq!(name(at(5, 5), rail), unnamed(STR_SV_STNAME_LAKESIDE));
    assert_eq!(name(at(25, 5), rail), unnamed(STR_SV_STNAME_WOODS));
    settings_game()
        .game_creation
        .landscape
        .set(LandscapeType::Tropic);
    assert_eq!(name(at(25, 5), rail), unnamed(STR_SV_STNAME_FOREST));
    let forest = site.station(3, |st| {
        base_station_base::set_string_id(st, STR_SV_STNAME_FOREST);
    });
    assert_ne!(name(at(25, 5), rail), unnamed(STR_SV_STNAME_FOREST));
    base_station_base::set_string_id(forest, STR_SV_STNAME_FALLBACK);
    settings_game()
        .game_creation
        .landscape
        .set(LandscapeType::Temperate);

    let extractive = IndustryLifeTypes::from_element(IndustryLifeType::Extractive);
    let spec = SpecBackup::set(STR_UNDEFINED, extractive);
    assert_eq!(name(at(45, 32), rail), unnamed(STR_SV_STNAME_MINES));
    drop(spec);
    let _spec = SpecBackup::set(STR_SV_STNAME_TRANSFER, extractive);
    let kind = IndustryType::from_base(0);
    assert_eq!(name(at(48, 32), rail), (STR_SV_STNAME_FALLBACK, kind));
    let first = site.station(4, |st| base_station_base::set_indtype(st, kind));
    let used: Vec<_> = (5..)
        .zip(default_names().filter(|&name| name != STR_SV_STNAME_TRANSFER))
        .map(|(id, name)| site.station(id, |st| base_station_base::set_string_id(st, name)))
        .collect();
    assert_eq!(name(at(45, 32), rail), unnamed(STR_SV_STNAME_TRANSFER));

    // Only the industry's name is in use again.
    for &st in &used {
        base_station_base::set_string_id(st, STR_SV_STNAME_FALLBACK);
    }
    assert_ne!(name(at(45, 32), rail).0, STR_SV_STNAME_MINES);
    base_station_base::set_indtype(first, IndustryType::IT_INVALID);
    base_station_base::set_string_id(first, STR_SV_STNAME_TRANSFER);
    let oilrig = StationNaming::STATIONNAMING_OILRIG;
    assert_eq!(name(at(5, 50), oilrig), unnamed(STR_SV_STNAME_OILFIELD));

    for (&st, name) in used
        .iter()
        .zip(default_names().filter(|&name| name != STR_SV_STNAME_TRANSFER))
    {
        base_station_base::set_string_id(st, name);
    }
    assert_eq!(name(at(5, 50), rail), unnamed(STR_SV_STNAME_FALLBACK));
    crate::animated_tile::exchange(previous);
}

/// The tile loop of a road waypoint: the arctic snow follows the snow line both ways, and the
/// tropical desert stays once it came. The roadside passes through barren ground to grass outside
/// a town, and to pavement inside.
#[test]
#[expect(unsafe_code, reason = "runs the tile loop over the test's map")]
fn a_road_waypoint_takes_the_ground_of_its_climate_and_town() {
    let tile = TileIndex::from_base(20 * 64 + 20);
    let map = TestMap::new(6, 6);
    let (_tables, _) = Tables::install(map.shared());
    crate::type_registry::reset_types();
    let mut site = Site::new(TileIndex::from_base(20 * 64 + 26), |_| {});
    site.station(0, |st| {
        base_station_base::add_facilities(
            st,
            StationFacilities::from_element(StationFacility::Waypoint),
        );
    });
    for corner in [0, 1, 64, 65] {
        site.map
            .set_height(TileIndex::from_base(tile.base() + corner), 1);
    }
    let s = site.shared();
    for climate in [LandscapeType::Arctic, LandscapeType::Tropic] {
        settings_game().game_creation.landscape.set(climate);
        settings_game().game_creation.snow_line_height.set(0);
        let set_radii = |radius| {
            // SAFETY: The fixture's live town; a field-sized store.
            unsafe { (*Site::town()).cache.squared_town_zone_radius = [radius; 5] };
        };
        set_radii(0);
        site.map.with_world(|world| {
            world.make_drive_through_road_stop(
                tile,
                MakeDriveThroughRoadStop {
                    station: OWNER,
                    road: OWNER,
                    tram: OWNER,
                    sid: StationID::from_base(0),
                    rst: StationType::RoadWaypoint,
                    road_rt: RoadType::ROADTYPE_ROAD,
                    tram_rt: RoadType::INVALID_ROADTYPE,
                    a: Axis::AXIS_X,
                },
            );
            let paved = Roadside::Paved;
            let _ = crate::station_map::set_road_waypoint_roadside(&world.types, tile, paved);
        });
        // `MP_STATION` over desert.
        site.map.set_kind(tile, 0x51);
        let arctic = climate == LandscapeType::Arctic;
        for (step, roadside) in [
            Roadside::Barren,
            Roadside::Grass,
            Roadside::Grass,
            Roadside::Grass,
            Roadside::Barren,
            Roadside::Paved,
        ]
        .into_iter()
        .enumerate()
        {
            if step == 2 {
                settings_game().game_creation.snow_line_height.set(2);
                site.map.set_tile_type(tile, TileType::MP_STATION);
            }
            if step == 4 {
                set_radii(u32::MAX);
            }
            site.map.with_world(|world| {
                let m = &world.types;
                // SAFETY: The test's live map and tables.
                unsafe { tile_loop_station(tile, s, m, 64, 64) };
                assert_eq!(
                    (
                        crate::station_map::is_road_waypoint_on_snow_or_desert(m, tile),
                        crate::station_map::get_road_waypoint_roadside(m, tile),
                    ),
                    (Some(!arctic || step < 2), Some(roadside)),
                    "{climate:?}, step {step}"
                );
            });
        }
    }
}

/// `Station::~Station` of a station with a loading vehicle, links and cargo: the vehicle leaves its
/// loading order and forgets the station. A link graph loses the station's node, and one with no
/// other node is unscheduled and deleted. The other station loses its flows from and through the
/// station and sends the cargo for it elsewhere; the station's own cargo is gone, and so are its
/// place in the index and its sign.
#[test]
#[expect(unsafe_code, reason = "builds and destroys the fixture's records")]
fn a_destroyed_station_leaves_no_vehicle_link_or_cargo_behind() {
    use crate::cargo_flow::FlowStat;
    use crate::linkgraph::live::join;
    use crate::linkgraph_type::{EdgeUpdateMode, EdgeUpdateModes, LinkGraphID};
    use crate::order_type::{OrderLoadType, OrderType, OrderUnloadType};
    use crate::station_service::fixture::{queue, store_cargo};
    use crate::vehicle::lifecycle::tests::tables;
    use crate::vehicle_base::VehicleRecord;

    // Binds the recording window and news tables.
    crate::window_func::testing::take();
    crate::news_func::testing::take();
    let mut stations = TestStations::new();
    let [victim, survivor] = [(4, 650), (7, 654)].map(|(id, xy)| {
        stations.add(StationID::from_base(id), |st| {
            base_station_base::set_xy(st, TileIndex::from_base(xy));
            base_station_base::set_owner(st, OWNER);
        })
    });
    let (victim_id, survivor_id) = (StationID::from_base(4), StationID::from_base(7));
    let mut map = TestMap::new(6, 6).with_shared(|s| {
        s.vehicle_pool = VEHICLES.with_borrow(crate::test_kit::TestVehicles::slot);
    });
    // The rerouted packet draws its next hop.
    tables::draw_max();
    map.set_tile_type(TileIndex::from_base(650), TileType::MP_ROAD);
    let shared: &'static Shared = leak(Shared { ..*map.shared() });
    crate::station::spatial::rebuild_station_kdtree(shared);

    let record = VehicleRecord::new(ptr::null_mut(), crate::vehicle_type::VehicleType::VEH_ROAD);
    let v = VehicleRef::of(record);
    VEHICLES.with_borrow_mut(|vehicles| vehicles.put(v));
    v.set_tile(TileIndex::from_base(650));
    v.set_engine_type(tables::PLAIN_ENGINE);
    let vehicles = tables::vehicles(&tables::Parts {
        scheduler: crate::vehicle::scheduler::SchedulerServices {
            train: tables::train_leaves(),
            ..crate::vehicle::scheduler::SchedulerServices::TEST_TABLE
        },
        ..tables::Parts::new(shared, |_, _| {})
    });
    let order = crate::orders::current_order(v);
    order.make_loading(false);
    order.set_load_type(OrderLoadType::NoLoad);
    order.set_unload_type(OrderUnloadType::NoUnload);
    v.set_last_station_visited(victim_id);
    v.set_last_loading_station(victim_id);
    queue(victim, record);

    let (shared_cargo, lone_cargo) = (CargoType::from_base(0), CargoType::from_base(1));
    crate::linkgraph_schedule::clear();
    let mut graphs = crate::linkgraph::live::fixture::TestLinkGraphs::new();
    let (graph_id, lone_id) = (LinkGraphID::from_base(0), LinkGraphID::from_base(1));
    let graph = graphs.add(graph_id, shared_cargo, |_| {});
    let lone = graphs.add(lone_id, lone_cargo, |_| {});
    // Queue both components so teardown must dequeue `lone` before deleting it while keeping
    // the surviving `graph` scheduled.
    crate::linkgraph_schedule::queue(graph);
    crate::linkgraph_schedule::queue(lone);
    // SAFETY: The fixture's own graphs and stations, which nothing else reaches.
    unsafe {
        join(graph, victim);
        join(graph, survivor);
        join(lone, victim);
        (&mut *graph).nodes[1].add_edge(
            NodeID::from_base(0),
            12,
            3,
            8,
            EdgeUpdateModes::from_element(EdgeUpdateMode::Increase)
                .with(EdgeUpdateModes::from_element(EdgeUpdateMode::Unrestricted)),
        );
        let flows =
            GoodsEntry::get_or_create_flows(base_station_base::goods(survivor, shared_cargo));
        (*flows).emplace(victim_id, FlowStat::new(victim_id, 7, false));
        let mut own = FlowStat::new(victim_id, 7, false);
        own.append_share(survivor_id, 9, false);
        (*flows).emplace(survivor_id, own);
    }
    store_cargo(survivor, shared_cargo, 5, victim_id);
    store_cargo(victim, shared_cargo, 11, survivor_id);
    let commands = leak(crate::station_cmd::CommandServicesTable {
        shared,
        links: leak(crate::station_service::Links {
            station_resolver: leak(crate::newgrf_station::Services::cargo_fixture(leak(
                crate::cargo_storage::Services {
                    shared,
                    payment: &tt::CARGO,
                },
            ))),
            ..tt::STATION_LINKS
        }),
        aircraft: leak(crate::aircraft::Leaves {
            shared,
            vehicle: vehicles,
            ..tt::AIRCRAFT_LEAVES
        }),
        vehicle: vehicles,
        ..tt::STATION_COMMANDS
    });
    COMMANDS.set(commands);
    // SAFETY: The visit table that `tables::vehicles` leaked.
    let visits = unsafe { &*(vehicles.visits)() };
    let visits = leak(crate::vehicle::visits::Services {
        refit: leak(crate::vehicle_transactions::refit::Services {
            common: leak(crate::vehicle_transactions::CommonServices {
                vehicles,
                orders: vehicles.orders(),
                ..tt::VEHICLE_COMMON
            }),
            ..crate::vehicle_transactions::refit::Services::TEST_TABLE
        }),
        ..*visits
    });
    let shared_with_commands = leak(Shared {
        station_commands,
        ..*shared
    });
    let catchment = leak(crate::station::CatchmentServices {
        shared: shared_with_commands,
        visits,
        ..tt::CATCHMENT
    });

    let airports =
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));
    crate::viewport::testing::bind();
    for (st, id) in [(victim, victim_id), (survivor, survivor_id)] {
        let mut sign = base_station_base::sign(st);
        sign.update_position(i32::from(id.base()), 0, b"", b"");
        base_station_base::set_sign(st, sign);
        kdtree::insert(ItemID::Station(id), &sign);
    }
    // SAFETY: The live station, whose record the pool still holds.
    unsafe { station_destruct(catchment, shared_with_commands, victim) };
    crate::newgrf_airport::exchange(airports);

    assert!(!v.current_order().is_type(OrderType::OT_LOADING));
    assert_eq!(
        (v.last_station_visited(), v.last_loading_station()),
        (StationID::Invalid, StationID::Invalid)
    );
    assert!(
        crate::linkgraph::live::LINKGRAPH_POOL
            .get_if_valid(lone_id)
            .is_none()
    );
    assert!(
        crate::linkgraph::live::LINKGRAPH_POOL
            .get_if_valid(graph_id)
            .is_some()
    );
    // SAFETY: Process-wide schedule state in an isolated test process.
    let scheduled = unsafe { &(*crate::linkgraph_schedule::instance()).schedule };
    assert!(!scheduled.contains(&lone));
    assert!(scheduled.contains(&graph));
    crate::linkgraph_schedule::clear();
    let node = crate::station_base::goods_node(survivor, shared_cargo);
    assert_eq!(node, NodeID::from_base(0));
    let survivor_goods = base_station_base::goods(survivor, shared_cargo);
    // SAFETY: The survivor's live graph and goods.
    unsafe {
        let nodes = &(&*graph).nodes;
        assert_eq!((nodes.len(), nodes[0].station), (1, survivor_id));
        assert!(nodes[0].edges.is_empty());
        let flows = &*GoodsEntry::flows(survivor_goods);
        assert!(flows.find(victim_id).is_none());
        let own = flows.find(survivor_id).expect("the survivor's own flow");
        assert_eq!(own.get_share(victim_id), 0);
        let cargo = &*GoodsEntry::cargo(survivor_goods);
        assert_eq!(cargo.available_count(), 5);
        assert!(!cargo.has_key(victim_id));
    }
    assert_eq!(
        GoodsEntry::total_count(base_station_base::goods(victim, shared_cargo)),
        0
    );
    let mut found = Vec::new();
    crate::station::spatial::for_all_stations_radius(shared, TileIndex::from_base(650), 8, |st| {
        found.push(st);
    });
    assert_eq!(found, [survivor]);
    assert_eq!(
        crate::viewport::testing::signs_in_tree(),
        [ItemID::Station(survivor_id)]
    );

    crate::station_service::fixture::clear_cargo(survivor, shared_cargo);
    crate::station_service::fixture::clear_cargo(victim, shared_cargo);
    crate::station::spatial::remove(shared, survivor_id);
    VEHICLES.with_borrow_mut(crate::test_kit::TestVehicles::clear);
    // SAFETY: The fixture's record, freed once.
    unsafe { VehicleRecord::delete(record) };
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static COMMANDS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(ptr::null()) };
    static CATCHMENT: Cell<*const crate::station::CatchmentServices> =
        const { Cell::new(ptr::null()) };
    static EVENTS: std::cell::RefCell<Vec<(crate::window_func::testing::Effect, bool, bool)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static WATCHED_ID: Cell<StationID> = const { Cell::new(StationID::Invalid) };
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    COMMANDS.get()
}
extern "C" fn station_catchment() -> *const crate::station::CatchmentServices {
    CATCHMENT.get()
}

/// `delete_station` ordering for a `Station`, a `Waypoint`, and a damaged-save `Station` whose
/// `facilities` byte was mutated to `StationFacility::Waypoint`:
/// 1. Derived teardown (`WC_STATION_VIEW` / `WC_WAYPOINT_VIEW`, `remove_order_from_all_vehicles`,
///    `kdtree::remove`) runs while the record is still live in `STATION_POOL`.
/// 2. `BaseStation::~BaseStation()` closes all four `VL_STATION_LIST` windows while still live
///    and marks the sign dirty.
/// 3. `STATION_POOL.delete` frees the slot.
/// 4. `PostDestructor` (`InvalidateWindowData(WC_SELECT_STATION, 0, 0, false)`) runs last and
///    observes `!BaseStation::get_if_valid(id)`.
#[test]
#[expect(
    unsafe_code,
    reason = "constructs and deletes pooled stations and vehicle orders"
)]
fn delete_station_runs_derived_base_pool_and_post_destructor_in_order() {
    use crate::order_type::{DestinationID, OrderListID, OrderType};
    use crate::orders::{Order, fixture::TestOrderLists};
    use crate::vehicle::lifecycle::tests::tables;
    use crate::vehicle_base::VehicleRecord;
    use crate::window_func::testing::Effect;

    fn record_window(effect: &Effect) {
        let alive = !BaseStation::get_if_valid(WATCHED_ID.get()).is_null();
        let rect = crate::gfx_func::testing::take_invalid_rect();
        let dirty = rect.left < rect.right && rect.top < rect.bottom;
        EVENTS.with_borrow_mut(|e| e.push((*effect, alive, dirty)));
    }

    let _stations = TestStations::new();
    let lists = TestOrderLists::new();
    crate::news_func::testing::take();
    let map = TestMap::new(6, 6).with_shared(|s| {
        s.station_commands = station_commands;
        s.station_catchment = station_catchment;
        s.vehicle_pool = VEHICLES.with_borrow(crate::test_kit::TestVehicles::slot);
    });
    let shared: &'static Shared = leak(Shared { ..*map.shared() });
    let vehicles = tables::vehicles(&tables::Parts::new(shared, |_, _| {}));
    // SAFETY: Process-lifetime visit table from `tables::vehicles`.
    let visits = unsafe { &*(vehicles.visits)() };
    CATCHMENT.set(leak(crate::station::CatchmentServices {
        shared,
        visits,
        ..tt::CATCHMENT
    }));
    COMMANDS.set(leak(crate::station_cmd::CommandServicesTable {
        shared,
        links: &tt::STATION_LINKS,
        aircraft: leak(crate::aircraft::Leaves {
            shared,
            vehicle: vehicles,
            ..tt::AIRCRAFT_LEAVES
        }),
        vehicle: vehicles,
        ..tt::STATION_COMMANDS
    }));
    let airports =
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));

    // One vehicle with both an `OT_GOTO_STATION` (id 10) and `OT_GOTO_WAYPOINT` (id 11) order.
    let record = VehicleRecord::new(ptr::null_mut(), VehicleType::VEH_TRAIN);
    let v = VehicleRef::of(record);
    v.set_owner(OWNER);
    VEHICLES.with_borrow_mut(|vs| vs.put(v));
    let list = lists.add_at(OrderListID::from_base(0));
    crate::orders::set_order_list(v, Some(list));
    // SAFETY: Fresh test order list and vehicle record.
    unsafe {
        (*list.record()).first_shared = record;
    }
    let st_id = StationID::from_base(10);
    let wp_id = StationID::from_base(11);
    let damaged_id = StationID::from_base(12);
    list.orders().push_back(Order::new(
        OrderType::OT_GOTO_STATION.to_underlying(),
        0,
        DestinationID::from(st_id),
    ));
    list.orders().push_back(Order::new(
        OrderType::OT_GOTO_WAYPOINT.to_underlying(),
        0,
        DestinationID::from(wp_id),
    ));
    list.orders().push_back(Order::new(
        OrderType::OT_GOTO_STATION.to_underlying(),
        0,
        DestinationID::from(damaged_id),
    ));

    let st = base_station_base::new_station_at(st_id, TileIndex::from_base(100)).unwrap();
    let wp = base_station_base::new_waypoint_at(wp_id, TileIndex::from_base(101)).unwrap();
    let damaged = base_station_base::new_station_at(damaged_id, TileIndex::from_base(102)).unwrap();
    // Mutate `damaged`'s facilities to `Waypoint` — concrete construction kind (`is_waypoint == false`)
    // must still dispatch `Station` teardown rather than `Waypoint` teardown.
    base_station_base::add_facilities(
        damaged,
        StationFacilities::from_element(StationFacility::Waypoint),
    );
    assert!(base_station_base::Waypoint::is_expected(damaged));

    crate::viewport::testing::bind();
    crate::gfx_func::testing::watch_screen_of(400, 400);
    crate::viewport::testing::open_viewport(0);
    for (rec, item) in [
        (st, ItemID::Station(st_id)),
        (wp, ItemID::Waypoint(wp_id)),
        (damaged, ItemID::Station(damaged_id)),
    ] {
        base_station_base::set_owner(rec, OWNER);
        let mut sign = base_station_base::sign(rec);
        sign.update_position(
            20 + i32::from(base_station_base::index(rec).base()) * 4,
            0,
            b"S",
            b"S",
        );
        base_station_base::set_sign(rec, sign);
        kdtree::insert(item, &sign);
    }
    crate::station::spatial::rebuild_station_kdtree(shared);

    let list_closes = |id: StationID| {
        [
            (WindowClass::WC_TRAINS_LIST, VehicleType::VEH_TRAIN),
            (WindowClass::WC_ROADVEH_LIST, VehicleType::VEH_ROAD),
            (WindowClass::WC_SHIPS_LIST, VehicleType::VEH_SHIP),
            (WindowClass::WC_AIRCRAFT_LIST, VehicleType::VEH_AIRCRAFT),
        ]
        .map(|(class, vtype)| {
            let number = VehicleListIdentifier {
                r#type: VehicleListType::VL_STATION_LIST,
                vtype,
                company: OWNER,
                index: u32::from(id.base()),
            }
            .to_window_number();
            (Effect::CloseWindowById(class, number, true, 0), true, false)
        })
    };

    for (order_idx, (rec, id, is_wp)) in [
        (st, st_id, false),
        (wp, wp_id, true),
        (damaged, damaged_id, false),
    ]
    .into_iter()
    .enumerate()
    {
        WATCHED_ID.set(id);
        EVENTS.with_borrow_mut(Vec::clear);
        crate::gfx_func::testing::take_invalid_rect();
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(record_window));

        // SAFETY: Live record in `STATION_POOL`, deleted once.
        unsafe { delete_station(shared, rec) };

        crate::window_func::testing::observe(None);
        assert!(BaseStation::get_if_valid(id).is_null());

        let events = EVENTS.with_borrow(Clone::clone);
        let mut expected = Vec::new();
        if is_wp {
            expected.push((
                Effect::CloseWindowById(
                    WindowClass::WC_WAYPOINT_VIEW,
                    WindowNumber::from(id),
                    true,
                    0,
                ),
                true,
                false,
            ));
        } else {
            expected.push((
                Effect::InvalidateWindowData(
                    WindowClass::WC_STATION_LIST,
                    WindowNumber::from(OWNER),
                    0,
                    false,
                ),
                true,
                false,
            ));
            expected.push((
                Effect::CloseWindowById(
                    WindowClass::WC_STATION_VIEW,
                    WindowNumber::from(id),
                    true,
                    0,
                ),
                true,
                false,
            ));
        }
        // `remove_order_from_all_vehicles` invokes `InvalidateVehicleOrder` twice (simulating
        // remove + re-add) while `st` is still live and bound.
        let data = i32::try_from(order_idx).unwrap() | (0xFF << 8);
        for _ in 0..2 {
            expected.push((
                Effect::SetWindowDirty(WindowClass::WC_VEHICLE_VIEW, WindowNumber::from(v.index())),
                true,
                false,
            ));
            expected.push((
                Effect::InvalidateWindowData(
                    WindowClass::WC_VEHICLE_ORDERS,
                    WindowNumber::from(v.index()),
                    data,
                    false,
                ),
                true,
                false,
            ));
            expected.push((
                Effect::InvalidateWindowData(
                    WindowClass::WC_VEHICLE_TIMETABLE,
                    WindowNumber::from(v.index()),
                    data,
                    false,
                ),
                true,
                false,
            ));
        }
        expected.extend(list_closes(id));
        // `sign.MarkDirty(ZoomLevel::Max)` runs at the end of `~BaseStation`, strictly before
        // `STATION_POOL.delete` and `PostDestructor`, so `PostDestructor` sees `alive == false`
        // and a non-empty dirty rectangle (`dirty == true`).
        expected.push((
            Effect::InvalidateWindowData(
                WindowClass::WC_SELECT_STATION,
                WindowNumber::from_base(0),
                0,
                false,
            ),
            false,
            true,
        ));
        assert_eq!(events, expected, "id {}", id.base());
    }

    assert_eq!(crate::viewport::testing::signs_in_tree(), []);
    // Every order targeting the deleted station, waypoint, and damaged station became `OT_DUMMY`.
    for i in 0..3 {
        assert_eq!(list.order(i).view().get_type(), OrderType::OT_DUMMY);
    }

    crate::newgrf_airport::exchange(airports);
    VEHICLES.with_borrow_mut(crate::test_kit::TestVehicles::clear);
    // SAFETY: The fixture's vehicle record, freed once.
    unsafe {
        (*record).orders = ptr::null_mut();
        VehicleRecord::delete(record);
    }
}

/// `OnTick_Station` expires both an unused `Station` and an unused `Waypoint` when `delete_ctr`
/// reaches 8, deleting each through `delete_station` and freeing its slot in `STATION_POOL`.
#[test]
#[expect(unsafe_code, reason = "runs on_tick_station over live pooled records")]
fn on_tick_station_expires_empty_station_and_waypoint() {
    use crate::vehicle::lifecycle::tests::tables;

    let _stations = TestStations::new();
    let _lists = crate::orders::fixture::TestOrderLists::new();
    crate::news_func::testing::take();
    crate::window_func::testing::take();
    crate::viewport::testing::bind();
    let map = TestMap::new(6, 6).with_shared(|s| {
        s.station_commands = station_commands;
        s.station_catchment = station_catchment;
        s.vehicle_pool = VEHICLES.with_borrow(crate::test_kit::TestVehicles::slot);
    });
    let shared: &'static Shared = leak(Shared { ..*map.shared() });
    let vehicles = tables::vehicles(&tables::Parts::new(shared, |_, _| {}));
    // SAFETY: Process-lifetime visit table from `tables::vehicles`.
    let visits = unsafe { &*(vehicles.visits)() };
    CATCHMENT.set(leak(crate::station::CatchmentServices {
        shared,
        visits,
        ..tt::CATCHMENT
    }));
    COMMANDS.set(leak(crate::station_cmd::CommandServicesTable {
        shared,
        links: &tt::STATION_LINKS,
        aircraft: leak(crate::aircraft::Leaves {
            shared,
            vehicle: vehicles,
            ..tt::AIRCRAFT_LEAVES
        }),
        vehicle: vehicles,
        ..tt::STATION_COMMANDS
    }));
    let airports =
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));

    // Both stations share index mod 250 == 0 so one big-tick expires both.
    let st_id = StationID::from_base(0);
    let wp_id = StationID::from_base(250);
    let st = base_station_base::new_station_at(st_id, TileIndex::from_base(100)).unwrap();
    let wp = base_station_base::new_waypoint_at(wp_id, TileIndex::from_base(101)).unwrap();
    base_station_base::set_owner(st, OWNER);
    base_station_base::set_owner(wp, OWNER);
    base_station_base::set_delete_ctr(st, 7);
    base_station_base::set_delete_ctr(wp, 7);
    crate::station::spatial::rebuild_station_kdtree(shared);

    crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
    crate::timer_game_tick::set_tick_counter(250);
    // SAFETY: Live tables and pooled stations.
    unsafe { crate::station_service::on_tick_station(shared, &tt::STATION_LINKS, visits) };

    assert!(BaseStation::get_if_valid(st_id).is_null());
    assert!(BaseStation::get_if_valid(wp_id).is_null());
    assert_eq!(STATION_POOL.num_items(), 0);
    crate::newgrf_airport::exchange(airports);
}
