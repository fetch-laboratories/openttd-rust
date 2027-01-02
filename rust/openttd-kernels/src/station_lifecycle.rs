/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Station naming, tile evolution and destruction (`station.cpp`, `waypoint.cpp`). All calls
//! run under the game-state mutex; raw field accesses and owner borrows end before a service
//! can reenter an owner.
#![allow(unsafe_code, clippy::cast_possible_truncation, clippy::too_many_lines)]
use crate::base_station_base::{self, BaseStation, STATION_POOL, Station};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype::{CargoClass, CargoClasses};
use crate::company_func::current_company;
use crate::company_type::CompanyID;
use crate::house::HouseZone;
use crate::industry_map::get_industry_type;
use crate::industry_type::IndustryType;
use crate::industrytype::{self, IndustryLifeType, IndustryLifeTypes};
use crate::landscape_type::LandscapeType;
use crate::linkgraph_type::NodeID;
use crate::map_func::{Map, TileTypeAccess};
use crate::math::is_inside_mm;
use crate::random_func;
use crate::road_map::Roadside;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::station_base::GoodsEntry;
use crate::station_cmd::StationNaming;
use crate::station_type::{
    AirportAnimationTrigger, StationAnimationTrigger, StationFacilities, StationFacility,
    StationID, StationType,
};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_NULL, STR_SV_STNAME, STR_SV_STNAME_AIRPORT, STR_SV_STNAME_ANNEXE, STR_SV_STNAME_BRANCH,
    STR_SV_STNAME_CENTRAL, STR_SV_STNAME_DOCKS, STR_SV_STNAME_EAST, STR_SV_STNAME_EXCHANGE,
    STR_SV_STNAME_FALLBACK, STR_SV_STNAME_FOREST, STR_SV_STNAME_HALT, STR_SV_STNAME_HEIGHTS,
    STR_SV_STNAME_HELIPORT, STR_SV_STNAME_LAKESIDE, STR_SV_STNAME_LOWER, STR_SV_STNAME_MINES,
    STR_SV_STNAME_NORTH, STR_SV_STNAME_OILFIELD, STR_SV_STNAME_SIDINGS, STR_SV_STNAME_SOUTH,
    STR_SV_STNAME_TRANSFER, STR_SV_STNAME_UPPER, STR_SV_STNAME_VALLEY, STR_SV_STNAME_WEST,
    STR_SV_STNAME_WOODS, STR_UNDEFINED,
};
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
use crate::vehiclelist::{VehicleListIdentifier, VehicleListType};
use crate::viewport::kdtree::{self, ItemID};
use crate::viewport::mark_tile_dirty_by_tile;
use crate::window_func::{
    close_window_by_id, invalidate_window_classes_data, invalidate_window_data,
    set_window_classes_dirty,
};
use crate::window_type::{WindowClass, WindowNumber};
use crate::zoom_type::ZoomLevel;

/// `StationNameInformation`: information to handle station action 0 property 24
/// correctly, with default-name and industry-type sets independent.
struct NameInformation {
    /// Used default station suffixes.
    used_names: [bool; (STR_SV_STNAME_FALLBACK.base() - STR_SV_STNAME.base()) as usize],
    /// Bit set indicating when an industry type has been found.
    indtypes: [bool; IndustryType::NUM_INDUSTRYTYPES.base() as usize],
}
impl NameInformation {
    fn is_available(&self, str: StringID) -> bool {
        native_assert!(is_inside_mm(
            str.base() as usize,
            STR_SV_STNAME.base() as usize,
            STR_SV_STNAME_FALLBACK.base() as usize,
        ));
        !self.used_names[(str.base() - STR_SV_STNAME.base()) as usize]
    }
    fn set_used(&mut self, str: StringID) {
        native_assert!(is_inside_mm(
            str.base() as usize,
            STR_SV_STNAME.base() as usize,
            STR_SV_STNAME_FALLBACK.base() as usize,
        ));
        self.used_names[(str.base() - STR_SV_STNAME.base()) as usize] = true;
    }
}
/// `CountMapSquareAround`: count the tiles matching `cmp` in the area around
/// the center tile.
fn count_map_square_around(
    tile: TileIndex,
    map: Map,
    size_y: u32,
    freeform: bool,
    mut cmp: impl FnMut(TileIndex) -> bool,
) -> i32 {
    let mut num = 0;
    for dx in -3..=3 {
        for dy in -3..=3 {
            let t = map.tile_add_wrap(tile, dx, dy, size_y, freeform);
            if t != TileIndex::INVALID_TILE && cmp(t) {
                num += 1;
            }
        }
    }
    num
}
/// `CMSAMine`: whether the tile is a mine.
fn cmsa_mine(tile: TileIndex, m: &TileTypeAccess) -> bool {
    /* No industry */
    if m.read(tile) != TileType::MP_INDUSTRY {
        return false;
    }
    let ind = crate::industry::get_by_tile(m, tile);
    let kind = crate::industry::industry_type(ind);
    /* No extractive industry */
    if !IndustryLifeTypes::from_base(unsafe { (*industrytype::get_industry_spec(kind)).life_type })
        .test(IndustryLifeType::Extractive)
    {
        return false;
    }
    let mut result = false;
    crate::industry::for_each_cargo_produced(ind, |cargo| {
        /* The industry extracts something non-liquid, i.e. no oil or plastic, so it is a mine.
         * Also the production of passengers and mail is ignored. */
        if !result
            && is_valid_cargo_type(cargo)
            && !crate::cargotype::cargo_spec_get(cargo).classes().any(
                CargoClasses::from_element(CargoClass::Liquid)
                    .with(CargoClasses::from_element(CargoClass::Passengers))
                    .with(CargoClasses::from_element(CargoClass::Mail)),
            )
        {
            result = true;
        }
    });
    result
}
/// `CMSAWater`: whether the tile is a water tile.
fn cmsa_water(tile: TileIndex, m: &TileTypeAccess) -> bool {
    m.read(tile) == TileType::MP_WATER
        && crate::water_map::is_water(m, tile).expect("tile is confirmed MP_WATER")
}
/// `CMSATree`: whether the tile is a tree tile.
fn cmsa_tree(tile: TileIndex, m: &TileTypeAccess) -> bool {
    m.read(tile) == TileType::MP_TREES
}
/// `GenerateStationName`'s scan of the other stations of the same town: their
/// industry types and used default names.
fn station_name_information(
    st: *mut BaseStation,
    town: *const crate::town::Town,
) -> NameInformation {
    let mut sni = NameInformation {
        used_names: [false; (STR_SV_STNAME_FALLBACK.base() - STR_SV_STNAME.base()) as usize],
        indtypes: [false; IndustryType::NUM_INDUSTRYTYPES.base() as usize],
    };
    for other in Station::iterate() {
        if other == st || base_station_base::town(other) != town {
            continue;
        }
        let indtype = base_station_base::indtype(other);
        if indtype != IndustryType::IT_INVALID {
            sni.indtypes[usize::from(indtype.base())] = true;
            let name = unsafe { (*industrytype::get_industry_spec(indtype)).station_name };
            if name != STR_UNDEFINED.base() {
                /* Filter for other industrytypes with the same name */
                for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
                    let indsp = industrytype::get_industry_spec(IndustryType::from_base(it));
                    if unsafe { (*indsp).enabled && (*indsp).station_name == name } {
                        sni.indtypes[usize::from(it)] = true;
                    }
                }
            }
            continue;
        }
        let str = base_station_base::string_id(other);
        if is_inside_mm(
            str.base() as usize,
            STR_SV_STNAME.base() as usize,
            STR_SV_STNAME_FALLBACK.base() as usize,
        ) {
            let mut str = str;
            if str == STR_SV_STNAME_FOREST {
                str = STR_SV_STNAME_WOODS;
            }
            sni.set_used(str);
        }
    }
    sni
}
/// `GenerateStationName`, including industry aliases and fallback exhaustion.
pub(crate) fn generate_station_name(
    st: *mut BaseStation,
    tile: TileIndex,
    name_class: StationNaming,
    shared: &Shared,
) -> StringID {
    let world = crate::map_func::World::new(shared);
    let map = world.dimensions;
    let size_y = world.size_y();
    let m = world.types;
    let freeform = settings_game().construction.freeform_edges.get();
    let town = base_station_base::town(st);
    let mut sni = station_name_information(st, town);
    let mut spiral =
        crate::spiral::square(map.tile_x(tile), map.tile_y(tile), 7, map.size_x(), size_y);
    while !spiral.is_end() {
        let indtile = map.tile_xy(spiral.x, spiral.y);
        spiral = spiral.advance(map.size_x(), size_y);
        if m.read(indtile) != TileType::MP_INDUSTRY {
            continue;
        }
        /* If the station name is undefined it means that it doesn't name a station */
        let indtype = get_industry_type(&m, indtile);
        let indsp = industrytype::get_industry_spec(indtype);
        if unsafe { (*indsp).station_name } == STR_UNDEFINED.base() {
            continue;
        }
        /* In all cases if an industry that provides a name is found two of
         * the standard names will be disabled. */
        sni.set_used(STR_SV_STNAME_OILFIELD);
        sni.set_used(STR_SV_STNAME_MINES);
        if sni.indtypes[usize::from(indtype.base())] {
            continue;
        }
        /* STR_NULL means it only disables oil rig/mines */
        if unsafe { (*indsp).station_name } != STR_NULL.base() {
            base_station_base::set_indtype(st, indtype);
            return STR_SV_STNAME_FALLBACK;
        }
        break;
    }
    /* check default names
     * Oil rigs/mines name could be marked not free by looking for a near by industry. */
    let class_name = match name_class {
        StationNaming::STATIONNAMING_AIRPORT => Some(STR_SV_STNAME_AIRPORT),
        StationNaming::STATIONNAMING_OILRIG => Some(STR_SV_STNAME_OILFIELD),
        StationNaming::STATIONNAMING_DOCK => Some(STR_SV_STNAME_DOCKS),
        StationNaming::STATIONNAMING_HELIPORT => Some(STR_SV_STNAME_HELIPORT),
        _ => None,
    };
    if let Some(name) = class_name
        && sni.is_available(name)
    {
        return name;
    }
    /* check mine? */
    if sni.is_available(STR_SV_STNAME_MINES)
        && count_map_square_around(tile, map, size_y, freeform, |at| cmsa_mine(at, &m)) >= 2
    {
        return STR_SV_STNAME_MINES;
    }
    /* check close enough to town to get central as name? */
    // SAFETY: The caller's live town; one field-sized read.
    let town_xy = unsafe { crate::town::position(town) };
    if map.distance_max(tile, town_xy) < 8 {
        if sni.is_available(STR_SV_STNAME) {
            return STR_SV_STNAME;
        }
        if sni.is_available(STR_SV_STNAME_CENTRAL) {
            return STR_SV_STNAME_CENTRAL;
        }
    }
    /* Check lakeside */
    if sni.is_available(STR_SV_STNAME_LAKESIDE)
        && map.distance_from_edge(tile, size_y) < 20
        && count_map_square_around(tile, map, size_y, freeform, |at| cmsa_water(at, &m)) >= 5
    {
        return STR_SV_STNAME_LAKESIDE;
    }
    /* Check woods */
    if sni.is_available(STR_SV_STNAME_WOODS)
        && (count_map_square_around(tile, map, size_y, freeform, |at| cmsa_tree(at, &m)) >= 8
            || count_map_square_around(tile, map, size_y, freeform, |at| {
                crate::industry::policy::is_tile_forest_industry(
                    at,
                    crate::industry::industry_services(),
                )
            }) >= 2)
    {
        return if settings_game().game_creation.landscape.get() == LandscapeType::Tropic {
            STR_SV_STNAME_FOREST
        } else {
            STR_SV_STNAME_WOODS
        };
    }
    /* check elevation compared to town */
    let z = crate::tile_map::get_tile_z(&m, tile, map.size_x(), size_y)
        .expect("station tile is within map bounds");
    let z2 = crate::tile_map::get_tile_z(&m, town_xy, map.size_x(), size_y)
        .expect("town tile is within map bounds");
    if z < z2 && sni.is_available(STR_SV_STNAME_VALLEY) {
        return STR_SV_STNAME_VALLEY;
    }
    if z > z2 && sni.is_available(STR_SV_STNAME_HEIGHTS) {
        return STR_SV_STNAME_HEIGHTS;
    }
    /* check direction compared to town */
    for name in if map.tile_x(tile) < map.tile_x(town_xy) {
        [STR_SV_STNAME_SOUTH, STR_SV_STNAME_WEST]
    } else {
        [STR_SV_STNAME_NORTH, STR_SV_STNAME_EAST]
    } {
        sni.set_used(name);
    }
    for name in if map.tile_y(tile) < map.tile_y(town_xy) {
        [STR_SV_STNAME_SOUTH, STR_SV_STNAME_EAST]
    } else {
        [STR_SV_STNAME_NORTH, STR_SV_STNAME_WEST]
    } {
        sni.set_used(name);
    }
    /* Remaining station names that can be used when a more specific name has not been used. */
    let fallback_names = [
        STR_SV_STNAME_NORTH,
        STR_SV_STNAME_SOUTH,
        STR_SV_STNAME_EAST,
        STR_SV_STNAME_WEST,
        STR_SV_STNAME_TRANSFER,
        STR_SV_STNAME_HALT,
        STR_SV_STNAME_EXCHANGE,
        STR_SV_STNAME_ANNEXE,
        STR_SV_STNAME_SIDINGS,
        STR_SV_STNAME_BRANCH,
        STR_SV_STNAME_UPPER,
        STR_SV_STNAME_LOWER,
    ];
    for str in fallback_names {
        if sni.is_available(str) {
            return str;
        }
    }
    STR_SV_STNAME_FALLBACK
}
/// `Station::AddFacility`: called when a new facility is built on the station. If
/// it is the first facility it also initializes the `xy` and `random_bits` members.
pub(crate) fn add_facility(
    st: *mut BaseStation,
    new_facility_bit: StationFacility,
    facil_xy: TileIndex,
    shared: &Shared,
) {
    if base_station_base::facilities(st) == StationFacilities::EMPTY {
        crate::station::spatial::station_move_sign(shared, st, facil_xy);
        base_station_base::set_random_bits(st, random_func::random() as u16);
    }
    base_station_base::add_facilities(st, StationFacilities::from_element(new_facility_bit));
    base_station_base::set_owner(st, current_company());
    base_station_base::set_build_date(st, crate::timer_game_common::calendar_date());
    set_window_classes_dirty(WindowClass::WC_VEHICLE_ORDERS);
}

/// `AnimateTile_Station`: animate the custom rail station, airport or road stop tile `tile`.
pub(crate) fn animate_tile_station(map: &crate::map_func::World<'_>, tile: TileIndex) {
    if map.has_station_rail(tile) {
        crate::newgrf_station::animate_station_tile(tile);
        return;
    }

    if map.is_airport(tile) {
        crate::newgrf_airport::animate_airport_tile(tile);
        return;
    }

    if map.is_any_road_stop_tile(tile) {
        crate::newgrf_roadstop::animate_road_stop_tile(tile);
    }
}

/// `TileLoop_Station`. The scheduler's map descriptor remains valid through the
/// original tile callbacks under the game-loop interval in world-state.md.
pub(crate) unsafe fn tile_loop_station(
    tile: TileIndex,
    shared: &Shared,
    m: &TileTypeAccess,
    size_x: u32,
    size_y: u32,
) {
    let map = crate::map_func::Map::from_log_x(size_x.trailing_zeros());
    let st = BaseStation::get_by_tile(&crate::map_func::World::new(shared), tile);
    let trigger_road_stop_animation = || {
        crate::newgrf_roadstop::trigger_road_stop_animation(
            st,
            tile,
            StationAnimationTrigger::TileLoop,
            CargoType::INVALID_CARGO,
        );
    };
    match m.asserted(shared, move |m| {
        crate::station_map::get_station_type(m, tile)
    }) {
        StationType::Airport => {
            crate::newgrf_airport::trigger_airport_tile_animation(
                Station::from(st),
                tile,
                AirportAnimationTrigger::TileLoop,
            );
        }
        StationType::Rail | StationType::RailWaypoint => {
            crate::newgrf_station::trigger_station_animation(
                st,
                tile,
                StationAnimationTrigger::TileLoop,
                CargoType::INVALID_CARGO,
            );
        }
        StationType::Dock | StationType::Oilrig | StationType::Buoy => {
            // StationType::Dock: only handle the water part; then fall through.
            if crate::station_map::get_station_type(m, tile)
                .is_some_and(|kind| kind == StationType::Dock)
                && !crate::tile_map::is_tile_flat(m, tile, size_x, size_y)
                    .expect("dock tile is within map bounds")
            {
                return;
            }
            // StationType::Oilrig (station part), StationType::Buoy.
            let world = crate::map_func::World {
                types: m.without_native_assert(),
                shared,
                dimensions: map,
            };
            // SAFETY: the getter lends the process-lifetime water table.
            let water = unsafe { &*(shared.water_services)() };
            crate::water::tile_loop_water_at(&crate::water::Flood::new(&world, water), tile);
        }
        StationType::Truck | StationType::Bus => trigger_road_stop_animation(),
        StationType::RoadWaypoint => {
            let on_snow_or_desert = || {
                m.asserted(shared, move |m| {
                    crate::station_map::is_road_waypoint_on_snow_or_desert(m, tile)
                })
            };
            let change = match settings_game().game_creation.landscape.get() {
                LandscapeType::Arctic => {
                    on_snow_or_desert()
                        != (crate::tile_map::get_tile_z(m, tile, size_x, size_y)
                            .expect("road waypoint tile is within map bounds")
                            > i32::from(crate::snow_line::get_snow_line()))
                }
                LandscapeType::Tropic => {
                    crate::tile_map::get_tropic_zone(m, tile)
                        .expect("road waypoint tile is within map bounds")
                        == crate::tile_type::TropicZone::TROPICZONE_DESERT
                        && !on_snow_or_desert()
                }
                _ => false,
            };
            if change {
                m.asserted(shared, move |m| {
                    crate::station_map::toggle_road_waypoint_on_snow_or_desert(m, tile)
                });
                mark_tile_dirty_by_tile(shared, tile);
            }
            let t = crate::town::spatial::closest_town_from_tile(shared, tile, u32::MAX);
            let new_zone = if t.is_null() {
                HouseZone::TownEdge
            } else {
                // SAFETY: `t` is not null, so a live town.
                unsafe { crate::town::get_town_radius_group(t, tile, map) }
            };
            /* Adjust road ground type depending on 'new_zone' */
            let new_rs = if new_zone == HouseZone::TownEdge {
                Roadside::Grass
            } else {
                Roadside::Paved
            };
            let cur_rs = m.asserted(shared, move |m| {
                crate::station_map::get_road_waypoint_roadside(m, tile)
            });
            if new_rs != cur_rs {
                m.asserted(shared, move |m| {
                    crate::station_map::set_road_waypoint_roadside(
                        m,
                        tile,
                        if cur_rs == Roadside::Barren {
                            new_rs
                        } else {
                            Roadside::Barren
                        },
                    )
                });
                mark_tile_dirty_by_tile(shared, tile);
            }
            trigger_road_stop_animation();
        }
        _ => {}
    }
}
/// `Station::~Station` (non-cleaning path); `CleanPool()` empties each `StationCargoList` via
/// `on_clean_base_station`.
/// Aircraft-hangar orders need special treatment, as the hangars are part of a
/// station (tile type `MP_STATION`) but the order type is `OT_GOTO_DEPOT`.
/// # Safety
/// `st` is a live station in `STATION_POOL`, still bound at its slot.
#[expect(
    unsafe_code,
    reason = "runs Station::~Station teardown over a live bound STATION_POOL record"
)]
unsafe fn station_destruct(
    catchment: &crate::station::CatchmentServices,
    shared: &Shared,
    st: *mut BaseStation,
) {
    let c = crate::newgrf_station::commands(shared);
    // SAFETY: `catchment.visits` is the process-lifetime visits service table.
    let visits = unsafe { &*catchment.visits };
    // Every loading vehicle leaves the station.
    loop {
        // SAFETY: `st` is live in `STATION_POOL`; `leave_station` unlinks the front entry.
        let front = unsafe { crate::station_service::loading_vehicles_begin(st) };
        if front.is_null() {
            break;
        }
        // SAFETY: `front` is a live node in `st`'s loading queue.
        let vehicle =
            VehicleRef::of(unsafe { crate::station_service::loading_vehicles_value(front) });
        crate::vehicle::visits::leave_station(vehicle, visits);
    }
    let id = base_station_base::index(st);
    // Normal aircraft targeting this airport lose their target.
    // SAFETY: `c.aircraft` is the process-lifetime aircraft leaves table.
    unsafe {
        crate::aircraft::invalidate_target(c.aircraft, id);
    }
    for cargo in 0..CargoType::NUM_CARGO.base() {
        let cargo = CargoType::from_base(cargo);
        let graph = crate::linkgraph::live::station_graph(st, cargo);
        if graph.is_null() {
            continue;
        }
        let mut node = 0;
        // SAFETY: `graph` is live in `LINKGRAPH_POOL`; borrows end before any station mutation.
        while node < unsafe { &*graph }.size().base() {
            // SAFETY: `node < (*graph).size()`.
            let other_id = unsafe { &*graph }.nodes[usize::from(node)].station;
            let other = Station::get(other_id);
            let flows = GoodsEntry::flows(base_station_base::goods(other, cargo));
            if !flows.is_null() {
                // SAFETY: `flows` is the live goods entry's flow map; borrow ends on this call.
                unsafe { &mut *flows }.erase(id);
                let destination = crate::station_base::goods_node(st, cargo);
                // SAFETY: `graph` is live and `node < (*graph).size()`.
                let edge_live = unsafe { &*graph }.nodes[usize::from(node)]
                    .edge(destination)
                    .is_some_and(|e| {
                        e.last_update() != crate::timer_game_economy::EconomyTime::INVALID_DATE
                    });
                if edge_live {
                    // SAFETY: `flows` and `c.links` are live; `delete_flows` ends before rerouting.
                    unsafe {
                        (&mut *flows).delete_flows(id);
                        crate::station_service::reroute_cargo(
                            other, cargo, id, other_id, &*c.links,
                        );
                    }
                }
            }
            node += 1;
        }
        // SAFETY: The station's live graph; no borrow of it is held.
        unsafe {
            crate::linkgraph::live::LinkGraph::remove_node(
                graph,
                crate::station_base::goods_node(st, cargo),
            );
        }
        // SAFETY: `graph` is still live in `LINKGRAPH_POOL` before `delete_graph`.
        if unsafe { &*graph }.size() == NodeID::from_base(0) {
            crate::linkgraph_schedule::dequeue(graph);
            // SAFETY: The empty live graph is dequeued and not read after deletion.
            unsafe { crate::linkgraph::live::delete_graph(graph) };
        }
    }
    // SAFETY: `c.vehicle` is the process-lifetime vehicle service table.
    let vehicles = unsafe { &*c.vehicle };
    for v in crate::vehicle_base::vehicles(shared) {
        /* Forget about this station if this station is removed */
        if v.last_station_visited() == id {
            v.set_last_station_visited(StationID::Invalid);
        }
        if v.last_loading_station() == id {
            v.set_last_loading_station(StationID::Invalid);
        }
    }
    /* Remove station from industries and towns that reference it. */
    // SAFETY: `catchment` is the process-lifetime catchment service table.
    let catchment_ctx = unsafe { crate::station::Ctx::new(catchment) };
    crate::station::remove_from_all_nearby_lists(st, &catchment_ctx);
    /* Clear the persistent storage. */
    crate::newgrf_storage::delete_storage(crate::station_base::Airport::psa(st));
    if base_station_base::owner(st) == CompanyID::OWNER_NONE {
        /* Invalidate all in case of oil rigs. */
        invalidate_window_classes_data(WindowClass::WC_STATION_LIST, 0, false);
    } else {
        crate::station_cmd::station_list_invalidation(st, 0);
    }
    close_window_by_id(
        WindowClass::WC_STATION_VIEW,
        WindowNumber::from(id),
        true,
        0,
    );
    /* Now delete all orders that go to the station */
    // SAFETY: The process-lifetime order table.
    crate::orders::remove_order_from_all_vehicles(
        crate::order_type::OrderType::OT_GOTO_STATION,
        crate::order_type::DestinationID::from(id),
        false,
        unsafe { &*(vehicles.orders)() },
    );
    /* Remove all news items */
    crate::news_func::delete_station_news(id);
    for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
        let list = GoodsEntry::cargo(base_station_base::goods(st, cargo));
        if !list.is_null() {
            // SAFETY: The goods entry's live list, which no reference covers.
            unsafe {
                crate::cargo_storage::StationCargoList::truncate(list, u32::MAX, None);
            }
        }
    }
    crate::cargo_storage::CargoPacket::invalidate_all_from_station(id);
    crate::station::spatial::remove(shared, id);
    kdtree::remove(ItemID::Station(id), &base_station_base::sign(st));
}

/// `delete st` for an ordinary (non-cleaning) station or waypoint deletion: runs derived
/// `~Station()` / `~Waypoint()` (dispatched on private construction kind `is_waypoint`,
/// matching original C++ virtual dispatch), then `BaseStation::~BaseStation()` while still live
/// and bound in [`STATION_POOL`], then releases the slot in [`STATION_POOL`], and finally runs
/// `BaseStation::PostDestructor`.
///
/// # Safety
/// `st` is null or a live record in [`STATION_POOL`], not read after deletion.
#[expect(
    unsafe_code,
    reason = "runs derived/base destructors and frees a live STATION_POOL record"
)]
pub(crate) unsafe fn delete_station(shared: &Shared, st: *mut BaseStation) {
    if st.is_null() {
        return;
    }
    let id = base_station_base::index(st);
    // 1. Derived destructor while `st` is still live and bound.
    if base_station_base::is_waypoint(st) {
        // `Waypoint::~Waypoint()` (`src/waypoint.cpp`).
        close_window_by_id(
            WindowClass::WC_WAYPOINT_VIEW,
            WindowNumber::from(id),
            true,
            0,
        );
        let commands = crate::newgrf_station::commands(shared);
        // SAFETY: `commands.vehicle` and `vehicles.orders` are the process-lifetime tables.
        let orders = unsafe {
            let vehicles = &*commands.vehicle;
            &*(vehicles.orders)()
        };
        crate::orders::remove_order_from_all_vehicles(
            crate::order_type::OrderType::OT_GOTO_WAYPOINT,
            crate::order_type::DestinationID::from(id),
            false,
            orders,
        );
        kdtree::remove(ItemID::Waypoint(id), &base_station_base::sign(st));
    } else {
        // `Station::~Station()` (`src/station.cpp`).
        // SAFETY: `shared.station_catchment` returns the process-lifetime catchment table.
        unsafe { station_destruct(&*(shared.station_catchment)(), shared, st) };
    }
    // 2. `BaseStation::~BaseStation()` while `st` is still live and bound.
    let owner = base_station_base::owner(st);
    for (class, vtype) in [
        (WindowClass::WC_TRAINS_LIST, VehicleType::VEH_TRAIN),
        (WindowClass::WC_ROADVEH_LIST, VehicleType::VEH_ROAD),
        (WindowClass::WC_SHIPS_LIST, VehicleType::VEH_SHIP),
        (WindowClass::WC_AIRCRAFT_LIST, VehicleType::VEH_AIRCRAFT),
    ] {
        let number = VehicleListIdentifier {
            r#type: VehicleListType::VL_STATION_LIST,
            vtype,
            company: owner,
            index: u32::from(id.base()),
        }
        .to_window_number();
        close_window_by_id(class, number, true, 0);
    }
    base_station_base::sign(st).base.mark_dirty(ZoomLevel::Max);
    // 3. Unbind, drop `BaseStation` and free its slot in `STATION_POOL`.
    // SAFETY: `st` is a live item in `STATION_POOL`, not read after deletion.
    unsafe { STATION_POOL.delete(st) };
    // 4. `BaseStation::PostDestructor`: runs after the slot is freed.
    invalidate_window_data(
        WindowClass::WC_SELECT_STATION,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `AirportMaintenanceCost`: the maintenance cost of all airports of a company.
#[must_use]
pub fn airport_maintenance_cost(owner: CompanyID) -> i64 {
    let mut total: i64 = 0;
    for st in Station::iterate() {
        if base_station_base::owner(st) == owner
            && base_station_base::facilities(st).test(StationFacility::Airport)
        {
            let spec = crate::station_base::station_airport_get_spec(st);
            total = total.saturating_add(
                crate::company::price(crate::economy_type::Price::PR_INFRASTRUCTURE_AIRPORT)
                    // SAFETY: A slot of the static array or the dummy constant; a field-sized
                    // load.
                    .saturating_mul(i64::from(unsafe { (*spec).maintenance_cost })),
            );
        }
    }
    /* 3 bits fraction for the maintenance cost factor. */
    total >> 3
}

#[cfg(test)]
mod evidence_tests;
