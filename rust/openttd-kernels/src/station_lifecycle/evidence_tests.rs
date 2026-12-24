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
use std::sync::PoisonError;

const OWNER: CompanyID = CompanyID::from_base(0);

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    /// `_settings_game.game_creation.landscape` and `snow_line_height`.
    static LANDSCAPE: Cell<u8> = const { Cell::new(0) };
    static SNOW_LINE: Cell<u8> = const { Cell::new(0) };
    /// The link graph deleted, and the one vehicle.
    static DELETED: Cell<*mut crate::linkgraph::live::LinkGraph> = const { Cell::new(ptr::null_mut()) };
    static VEHICLE: Cell<Option<VehicleRef>> = const { Cell::new(None) };
    static REMOVED_SIGN: Cell<Option<StationID>> = const { Cell::new(None) };
}

fn settings() -> *const crate::settings_type::SettingAddresses {
    leak(crate::settings_type::SettingAddresses {
        landscape: LANDSCAPE.with(Cell::as_ptr),
        snow_line_height: SNOW_LINE.with(Cell::as_ptr),
        ..crate::settings_type::SettingAddresses::NULL
    })
}

/// A map of 64 by 64 tiles with one town at `town`, whose stations are `stations`.
struct Site {
    map: TestMap,
    towns: crate::town::record::fixture::TestTowns,
    stations: &'static mut TestStations,
}
impl Site {
    fn new(town: TileIndex, configure: impl FnOnce(&mut Shared)) -> Self {
        let stations = Box::leak(Box::new(TestStations::new()));
        let map = TestMap::new(6, 6).with_shared(|s| {
            s.settings = settings();
            s.station_pool = stations.slot();
            s.kdtree_partition = crate::kdtree::test_partition;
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
    /// The lifecycle table over the map's shared table.
    fn services(&self) -> &'static Services {
        let shared: &'static Shared = leak(Shared {
            ..*self.map.shared()
        });
        let world = leak(crate::station_service::World {
            shared,
            environment: crate::services::EnvironmentServices {
                freeform_edges: tt::const_false0,
                ..crate::services::EnvironmentServices::TEST_TABLE
            },
            ..tt::STATION_WORLD
        });
        leak(Services {
            shared,
            catchment: leak(crate::station::CatchmentServices {
                shared,
                station: &raw const *world,
                ..tt::CATCHMENT
            }),
            ..Services::TEST_TABLE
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
#[expect(unsafe_code, reason = "the static spec, under the test lock")]
impl SpecBackup {
    fn set(station_name: StringID, life_type: IndustryLifeTypes) -> Self {
        let spec = Services::spec(IndustryType::from_base(0)).cast_mut();
        // SAFETY: The caller holds the test lock; field-sized accesses.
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
#[expect(unsafe_code, reason = "the static spec, under the test lock")]
impl Drop for SpecBackup {
    fn drop(&mut self) {
        let spec = Services::spec(IndustryType::from_base(0)).cast_mut();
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
    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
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
    let s = site.services();
    let previous = crate::animated_tile::exchange(leak(crate::animated_tile::Services {
        industries: leak(crate::industry::Services {
            shared: s.shared,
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
    LANDSCAPE.set(LandscapeType::Tropic.to_underlying());
    assert_eq!(name(at(25, 5), rail), unnamed(STR_SV_STNAME_FOREST));
    let forest = site.station(3, |st| {
        base_station_base::set_string_id(st, STR_SV_STNAME_FOREST);
    });
    assert_ne!(name(at(25, 5), rail), unnamed(STR_SV_STNAME_FOREST));
    base_station_base::set_string_id(forest, STR_SV_STNAME_FALLBACK);
    LANDSCAPE.set(LandscapeType::Temperate.to_underlying());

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
    assert_eq!(name(at(50, 32), rail), unnamed(STR_SV_STNAME_TRANSFER));

    // Only the industry's name is in use again.
    for &st in &used {
        base_station_base::set_string_id(st, STR_SV_STNAME_FALLBACK);
    }
    assert_ne!(name(at(50, 32), rail).0, STR_SV_STNAME_MINES);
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
    // The tables hold the test lock, which the town pool needs.
    let (_tables, _) = Tables::install(map.shared());
    let _masks = crate::type_registry::DefaultRoadTypeMasks::new();
    let mut site = Site::new(TileIndex::from_base(20 * 64 + 26), |s| {
        s.mark_dirty = tt::noop1;
    });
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
    let s = site.services();
    for climate in [LandscapeType::Arctic, LandscapeType::Tropic] {
        LANDSCAPE.set(climate.to_underlying());
        SNOW_LINE.set(0);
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
                SNOW_LINE.set(2);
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

extern "C" fn delete_graph(graph: *mut crate::linkgraph::live::LinkGraph) {
    assert!(DELETED.replace(graph).is_null(), "one graph is deleted");
}
extern "C" fn vehicle_next(from: u32) -> Option<VehicleRef> {
    VEHICLE.get().filter(|v| from <= v.index().base())
}
extern "C" fn no_viewport(_: VehicleRef, _: bool, _: bool) {}
extern "C" fn sign_valid(_: *mut BaseStation) -> bool {
    true
}
extern "C" fn remove_sign(id: StationID) {
    REMOVED_SIGN.set(Some(id));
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
    use crate::linkgraph::live::{LinkGraph, join};
    use crate::linkgraph_type::{EdgeUpdateMode, EdgeUpdateModes, LinkGraphID};
    use crate::order_type::{OrderLoadType, OrderType, OrderUnloadType};
    use crate::station_service::fixture::{queue, store_cargo};
    use crate::vehicle::lifecycle::tests::tables;
    use crate::vehicle_base::VehicleRecord;

    let _lock = crate::town::tests::GLOBAL_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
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
        s.station_pool = stations.slot();
        s.kdtree_partition = crate::kdtree::test_partition;
        s.vehicle_next = vehicle_next;
        s.sprite_groups = sprite_groups;
        s.tick_counter = tt::const_default0;
        // The rerouted packet draws its next hop.
        s.random = tables::random_max;
    });
    map.set_tile_type(TileIndex::from_base(650), TileType::MP_ROAD);
    let shared: &'static Shared = leak(Shared { ..*map.shared() });
    crate::station::spatial::rebuild_station_kdtree(shared);

    let record = VehicleRecord::new(ptr::null_mut(), crate::vehicle_type::VehicleType::VEH_ROAD);
    let v = VehicleRef::of(record);
    VEHICLE.set(Some(v));
    v.set_tile(TileIndex::from_base(650));
    v.set_engine_type(tables::PLAIN_ENGINE);
    let vehicles = tables::vehicles(&tables::Parts {
        scheduler: crate::vehicle::scheduler::SchedulerServices {
            train: tables::train_leaves(no_viewport),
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
    let [graph, lone]: [*mut LinkGraph; 2] =
        [(0, shared_cargo), (1, lone_cargo)].map(|(id, cargo)| {
            Box::into_raw(Box::new(LinkGraph {
                index: LinkGraphID::from_base(id),
                ..LinkGraph::new(cargo)
            }))
        });
    let graphs = graph_pool([graph, lone]);
    let live = leak(crate::linkgraph::live::Services {
        pool: graphs,
        delete_graph,
        shared,
        ..tt::LINK_GRAPHS
    });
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
        station: leak(crate::station_service::World {
            graphs: live,
            shared,
            ..tt::STATION_WORLD
        }),
        links: leak(crate::station_service::Links {
            graphs: live,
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
    let s = leak(Services {
        catchment: leak(crate::station::CatchmentServices {
            shared: leak(Shared {
                station_commands,
                ..*shared
            }),
            visits,
            ..tt::CATCHMENT
        }),
        shared: leak(Shared {
            station_commands,
            ..*shared
        }),
        remove_sign,
        sign_valid,
    });

    let airports =
        crate::newgrf_airport::exchange(leak(crate::newgrf_airport::Services::with_shared(shared)));
    // SAFETY: The live station, whose record the pool still holds.
    unsafe { station_destruct(s, victim) };
    crate::newgrf_airport::exchange(airports);

    assert!(!v.current_order().is_type(OrderType::OT_LOADING));
    assert_eq!(
        (v.last_station_visited(), v.last_loading_station()),
        (StationID::Invalid, StationID::Invalid)
    );
    assert_eq!(DELETED.get(), lone);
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
    assert_eq!(REMOVED_SIGN.get(), Some(victim_id));

    crate::station_service::fixture::clear_cargo(survivor, shared_cargo);
    crate::station_service::fixture::clear_cargo(victim, shared_cargo);
    crate::station::spatial::remove(shared, survivor_id);
    VEHICLE.set(None);
    // SAFETY: The fixture's record, freed once.
    unsafe { VehicleRecord::delete(record) };
}

#[cfg(test)] // tools/test-kernel-state.py reads this file without its parent.
thread_local! {
    static COMMANDS: Cell<*const crate::station_cmd::CommandServicesTable> =
        const { Cell::new(ptr::null()) };
}
extern "C" fn station_commands() -> *const crate::station_cmd::CommandServicesTable {
    COMMANDS.get()
}
extern "C" fn delete_storage(_: *mut crate::newgrf_storage::PersistentStorage) {}
extern "C" fn sprite_groups() -> *const crate::newgrf_spritegroup::Services {
    leak(crate::newgrf_spritegroup::TEST_TABLE.with_storage(leak(
        crate::newgrf_storage::Services {
            delete_storage,
            ..crate::newgrf_storage::Services::TEST_TABLE
        },
    )))
}
/// A graph pool's descriptor slot with `graphs` at their indices.
fn graph_pool(
    graphs: [*mut crate::linkgraph::live::LinkGraph; 2],
) -> *const *const crate::pool::PoolDescriptor {
    let pool = Box::leak(Box::new(crate::test_kit::TestPool::<
        crate::linkgraph_type::LinkGraphID,
        crate::linkgraph::live::LinkGraph,
        std::ffi::c_void,
    >::new(16)));
    for (index, graph) in graphs.into_iter().enumerate() {
        pool.insert(index, ptr::without_provenance_mut(index + 1), graph);
    }
    pool.descriptor_slot()
}
