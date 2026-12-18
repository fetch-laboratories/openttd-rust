/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Station naming, tile evolution and destruction. Native shells retain their pool
//! identities and unmoved fields. All calls run under the game-state mutex; raw
//! field accesses and owner borrows end before a service can reenter an owner.
#![allow(unsafe_code, clippy::cast_possible_truncation, clippy::too_many_lines)]
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype::{CargoClass, CargoClasses};
use crate::company_type::CompanyID;
use crate::house::HouseZone;
use crate::industry_map::{get_industry_by_tile, get_industry_type};
use crate::industry_type::IndustryType;
use crate::industrytype::{IndustryLifeType, IndustryLifeTypes};
use crate::landscape_type::LandscapeType;
use crate::linkgraph_type::NodeID;
use crate::map_func::Map;
use crate::map_func::TileTypeAccess;
use crate::math::is_inside_mm;
use crate::road_map::Roadside;
use crate::services::Services as Shared;
use crate::station::BaseStation;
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
use crate::vehicle_type::VehicleID;
use crate::window_func::close_window_by_id;
use crate::window_type::{WindowClass, WindowNumber};

use crate::industrytype::{self, IndustrySpec};
use crate::services_assert::native_assert;
#[repr(C)]
pub struct Services {
    pub shared: &'static Shared,
    pub catchment: &'static crate::station::CatchmentServices,
    pub industry_type: extern "C" fn(*mut BaseStation) -> u8,
    pub set_industry_type: extern "C" fn(*mut BaseStation, u8),
    pub cleaning_pool: extern "C" fn() -> bool,
    pub sign_valid: extern "C" fn(*mut BaseStation) -> bool,
    pub remove_sign: extern "C" fn(StationID),
    pub airport_maintenance: extern "C" fn(*const crate::station_cmd::AirportSpec) -> u16,
}
impl Services {
    fn commands(&self) -> &crate::station_cmd::CommandServicesTable {
        unsafe { &*(self.shared.station_commands)() }
    }
    fn vehicle_resolver(&self) -> &crate::newgrf_vehicle::Services {
        unsafe { &*((*self.commands().vehicle).newgrf)() }
    }
    fn map_access(&self) -> TileTypeAccess {
        crate::map_func::World::new(self.shared).types
    }
    /// `GetIndustrySpec`.
    fn spec(kind: IndustryType) -> *const IndustrySpec {
        industrytype::get_industry_spec(kind).cast_const()
    }
}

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
fn cmsa_mine(tile: TileIndex, m: &TileTypeAccess, s: &Services) -> bool {
    /* No industry */
    if m.read(tile) != TileType::MP_INDUSTRY {
        return false;
    }
    let shell = get_industry_by_tile(m, tile, s.catchment.industry_by_id);
    let owner = (s.catchment.industry_owner)(shell);
    let kind = crate::industry::industry_type(owner);
    /* No extractive industry */
    if !IndustryLifeTypes::from_base(unsafe { (*Services::spec(kind)).life_type })
        .test(IndustryLifeType::Extractive)
    {
        return false;
    }
    let mut result = false;
    crate::industry::for_each_cargo_produced(owner, |cargo| {
        /* The industry extracts something non-liquid, i.e. no oil or plastic, so it is a mine.
         * Also the production of passengers and mail is ignored. */
        if !result
            && is_valid_cargo_type(cargo)
            && !crate::cargotype::cargo_spec_get(crate::cargo_registry::services(), cargo)
                .classes()
                .any(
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
    town: *const crate::town_type::TownHandle,
    s: &Services,
) -> NameInformation {
    let mut sni = NameInformation {
        used_names: [false; (STR_SV_STNAME_FALLBACK.base() - STR_SV_STNAME.base()) as usize],
        indtypes: [false; IndustryType::NUM_INDUSTRYTYPES.base() as usize],
    };
    let mut from = 0;
    loop {
        let other = (s.catchment.next_station)(from);
        if other.is_null() {
            break;
        }
        from = u32::from((s.catchment.id)(other).base()) + 1;
        if other == st || (s.commands().station_town)(other) != town {
            continue;
        }
        let indtype = IndustryType::from_base((s.industry_type)(other));
        if indtype != IndustryType::IT_INVALID {
            sni.indtypes[usize::from(indtype.base())] = true;
            let name = unsafe { (*Services::spec(indtype)).station_name };
            if name != STR_UNDEFINED.base() {
                /* Filter for other industrytypes with the same name */
                for it in 0..IndustryType::NUM_INDUSTRYTYPES.base() {
                    let indsp = Services::spec(IndustryType::from_base(it));
                    if unsafe { (*indsp).enabled && (*indsp).station_name == name } {
                        sni.indtypes[usize::from(it)] = true;
                    }
                }
            }
            continue;
        }
        let str = (s.commands().string_id)(other);
        if is_inside_mm(
            str as usize,
            STR_SV_STNAME.base() as usize,
            STR_SV_STNAME_FALLBACK.base() as usize,
        ) {
            let mut str = StringID::from_base(str);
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
    s: &Services,
) -> StringID {
    let m = s.map_access();
    let map = s.shared.map();
    let size_y = crate::map_func::World::new(s.shared).size_y();
    let freeform = (unsafe { &*s.catchment.station }.environment.freeform_edges)();
    let town = (s.commands().station_town)(st);
    let mut sni = station_name_information(st, town, s);
    let mut spiral =
        crate::spiral::square(map.tile_x(tile), map.tile_y(tile), 7, map.size_x(), size_y);
    while !spiral.is_end() {
        let indtile = map.tile_xy(spiral.x, spiral.y);
        spiral = spiral.advance(map.size_x(), size_y);
        if m.read(indtile) != TileType::MP_INDUSTRY {
            continue;
        }
        /* If the station name is undefined it means that it doesn't name a station */
        let indtype = get_industry_type(
            &m,
            indtile,
            s.catchment.industry_by_id,
            s.catchment.industry_owner,
        );
        let indsp = Services::spec(indtype);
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
            (s.set_industry_type)(st, indtype.base());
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
        && count_map_square_around(tile, map, size_y, freeform, |at| cmsa_mine(at, &m, s)) >= 2
    {
        return STR_SV_STNAME_MINES;
    }
    /* check close enough to town to get central as name? */
    let town_xy = unsafe { crate::town::position((s.shared.town_owner)(town)) };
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
                crate::industry::policy::is_tile_forest_industry(at, unsafe {
                    &*crate::animated_tile::services().industries
                })
            }) >= 2)
    {
        return if s.shared.settings().landscape() == LandscapeType::Tropic {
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
    s: &Services,
) {
    let c = s.commands();
    let world = unsafe { &*c.station };
    if StationFacilities::from_base((world.facilities)(st)) == StationFacilities::EMPTY {
        crate::station::spatial::station_move_sign(s.shared, st, facil_xy);
        (crate::newgrf_station::services().set_random_bits)(
            st,
            (s.shared.random)(std::ptr::null_mut()) as u16,
        );
    }
    (c.set_facility_bits)(st, StationFacilities::from_element(new_facility_bit).base());
    (c.set_station_owner)(st, (s.shared.current_company)());
    (c.set_build_date)(st, crate::timer_game_common::calendar_date().base());
    (c.orders_dirty)();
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
    s: &Services,
    m: &TileTypeAccess,
    size_x: u32,
    size_y: u32,
) {
    let map = crate::map_func::Map::from_log_x(size_x.trailing_zeros());
    let st = crate::base_station_base::get_by_tile(s.shared, tile);
    let trigger_road_stop_animation = || {
        crate::newgrf_roadstop::trigger_road_stop_animation(
            st,
            tile,
            StationAnimationTrigger::TileLoop,
            CargoType::INVALID_CARGO,
        );
    };
    match m.asserted(s.shared, move |m| {
        crate::station_map::get_station_type(m, tile)
    }) {
        StationType::Airport => {
            crate::newgrf_airport::trigger_airport_tile_animation(
                (crate::newgrf_station::stations(s.shared).as_station)(st),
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
                shared: s.shared,
                dimensions: map,
            };
            // SAFETY: the getter lends the process-lifetime water table.
            let water = unsafe { &*(s.shared.water_services)() };
            crate::water::tile_loop_water_at(&crate::water::Flood::new(&world, water), tile);
        }
        StationType::Truck | StationType::Bus => trigger_road_stop_animation(),
        StationType::RoadWaypoint => {
            let on_snow_or_desert = || {
                m.asserted(s.shared, move |m| {
                    crate::station_map::is_road_waypoint_on_snow_or_desert(m, tile)
                })
            };
            let change = match s.shared.settings().landscape() {
                LandscapeType::Arctic => {
                    on_snow_or_desert()
                        != (crate::tile_map::get_tile_z(m, tile, size_x, size_y)
                            .expect("road waypoint tile is within map bounds")
                            > i32::from(crate::snow_line::get_snow_line(s.shared)))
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
                m.asserted(s.shared, move |m| {
                    crate::station_map::toggle_road_waypoint_on_snow_or_desert(m, tile)
                });
                (s.shared.mark_dirty)(tile.base());
            }
            let t = crate::town::spatial::closest_town_from_tile(s.shared, tile, u32::MAX);
            let new_zone = if t.is_null() {
                HouseZone::TownEdge
            } else {
                unsafe { crate::town::get_town_radius_group((s.shared.town_owner)(t), tile, map) }
            };
            /* Adjust road ground type depending on 'new_zone' */
            let new_rs = if new_zone == HouseZone::TownEdge {
                Roadside::Grass
            } else {
                Roadside::Paved
            };
            let cur_rs = m.asserted(s.shared, move |m| {
                crate::station_map::get_road_waypoint_roadside(m, tile)
            });
            if new_rs != cur_rs {
                m.asserted(s.shared, move |m| {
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
                (s.shared.mark_dirty)(tile.base());
            }
            trigger_road_stop_animation();
        }
        _ => {}
    }
}
/// `Station::~Station`; the native destructor retains only member destruction.
/// Aircraft-hangar orders need special treatment, as the hangars are part of a
/// station (tile type `MP_STATION`) but the order type is `OT_GOTO_DEPOT`.
/// # Safety
/// `st` is the live station being destroyed; its native members outlive this call.
unsafe fn station_destruct(s: &Services, st: *mut BaseStation) {
    let c = s.commands();
    let w = unsafe { &*c.station };
    let links = unsafe { &*c.links };
    let state = (w.owner)(st);
    if (s.cleaning_pool)() {
        for cargo in (0..CargoType::NUM_CARGO.base()).map(CargoType::from_base) {
            let list = links.station_cargo(st, cargo);
            if !list.is_null() {
                // SAFETY: The goods entry's live list; no other reference covers it.
                unsafe { (*list.cast_mut()).on_clean_pool() };
            }
        }
        return;
    }
    let visits = unsafe { &*s.catchment.visits };
    // Every loading vehicle leaves the station.
    loop {
        let front = unsafe { crate::station_service::loading_vehicles_begin(state) };
        if front.is_null() {
            break;
        }
        let vehicle = unsafe {
            VehicleRef::from_shell(
                crate::station_service::loading_vehicles_value(front),
                visits.vehicles(),
            )
        };
        crate::vehicle::visits::leave_station(vehicle, visits);
    }
    let id = (s.catchment.id)(st);
    // Normal aircraft targeting this airport lose their target.
    unsafe {
        crate::aircraft::invalidate_target(c.aircraft, id);
    }
    let graphs = w.graphs;
    let storage = links.storage();
    for cargo in 0..CargoType::NUM_CARGO.base() {
        let graph = graphs.get(crate::linkgraph_type::LinkGraphID::from_base((graphs
            .graph_id)(
            st, cargo
        )));
        if graph.is_null() {
            continue;
        }
        let owner = graph;
        let mut node = 0;
        while node < unsafe { &*owner }.size().base() {
            let other_id = unsafe { &*owner }.nodes[usize::from(node)].station;
            let other = (w.get)(other_id.base());
            let goods = (links.goods_entry)(other, cargo);
            let flows = (storage.flow_map)(goods);
            if !flows.is_null() {
                unsafe { &mut *flows }.erase(id);
                let destination = NodeID::from_base((graphs.node)(st, cargo));
                let edge_live = unsafe { &*owner }.nodes[usize::from(node)]
                    .edge(destination)
                    .is_some_and(|e| {
                        e.last_update() != crate::timer_game_economy::EconomyTime::INVALID_DATE
                    });
                if edge_live {
                    unsafe {
                        (&mut *flows).delete_flows(id);
                        crate::station_service::reroute_cargo(
                            other,
                            CargoType::from_base(cargo),
                            id,
                            other_id,
                            w,
                            &*c.links,
                        );
                    }
                }
            }
            node += 1;
        }
        unsafe {
            crate::linkgraph::live::LinkGraph::remove_node(
                graph,
                NodeID::from_base((graphs.node)(st, cargo)),
                graphs,
            );
        }
        if unsafe { &*owner }.size() == NodeID::from_base(0) {
            crate::linkgraph_schedule::dequeue(graph);
            (graphs.delete_graph)(graph);
        }
    }
    let vehicles = unsafe { &*c.vehicle };
    let resolver = s.vehicle_resolver();
    let mut from = VehicleID::from_base(0);
    while let Some(v) = (s.shared.vehicle_next)(from.base()) {
        from = VehicleID::from_base(v.index(resolver).base().wrapping_add(1));
        /* Forget about this station if this station is removed */
        if v.last_station_visited() == id {
            v.set_last_station_visited(StationID::Invalid);
        }
        if v.last_loading_station(visits) == id {
            v.set_last_loading_station(visits, StationID::Invalid);
        }
    }
    /* Remove station from industries and towns that reference it. */
    let catchment = unsafe { crate::station::Ctx::new(s.catchment) };
    crate::station::remove_from_all_nearby_lists(st, (catchment.c.owner)(st), &catchment);
    /* Clear the persistent storage. */
    (c.delete_airport_storage)(st);
    if CompanyID::from_base((w.station_owner)(st)) == CompanyID::OWNER_NONE {
        /* Invalidate all in case of oil rigs. */
        (c.station_list_classes_invalidate)();
    } else {
        (w.station_list_invalidation)(st, 0);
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
        let list = links.station_cargo(st, cargo);
        if !list.is_null() {
            unsafe {
                crate::cargo_storage::StationCargoList::truncate(
                    list.cast_mut(),
                    storage,
                    u32::MAX,
                    None,
                );
            }
        }
    }
    unsafe {
        crate::cargo_storage::CargoPacket::invalidate_all_from_station(storage, id);
    }
    crate::station::spatial::remove(s.shared, id);
    if (s.sign_valid)(st) {
        (s.remove_sign)(id);
    }
}
/// # Safety
/// As `station_destruct`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_destruct(s: &Services, st: *mut BaseStation) {
    unsafe { station_destruct(s, st) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_maintenance(s: &Services, owner: u8) -> i64 {
    airport_maintenance_cost(s, CompanyID::from_base(owner))
}
/// `AirportMaintenanceCost`: the maintenance cost of all airports of a company.
pub(crate) fn airport_maintenance_cost(s: &Services, owner: CompanyID) -> i64 {
    let c = s.commands();
    let w = unsafe { &*c.station };
    let mut total: i64 = 0;
    let mut from = 0;
    loop {
        let st = (s.catchment.next_station)(from);
        if st.is_null() {
            break;
        }
        from = u32::from((s.catchment.id)(st).base()) + 1;
        if CompanyID::from_base((w.station_owner)(st)) == owner
            && StationFacilities::from_base((w.facilities)(st)).test(StationFacility::Airport)
        {
            let spec =
                crate::station_base::station_airport_get_spec(st, crate::newgrf_airport::runtime());
            total = total.saturating_add(
                crate::company::price(crate::economy_type::Price::PR_INFRASTRUCTURE_AIRPORT)
                    .saturating_mul(i64::from((s.airport_maintenance)(spec))),
            );
        }
    }
    /* 3 bits fraction for the maintenance cost factor. */
    total >> 3
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStationLifecycleServices" ["probe"] => Services { shared, catchment, industry_type, set_industry_type, cleaning_pool, sign_valid, remove_sign, airport_maintenance };
}

/// Test-only table for `crate::test_tables`; its private fields keep it in this module.
#[cfg(test)]
pub(crate) const TEST_TABLE: crate::station_lifecycle::Services =
    crate::station_lifecycle::Services {
        shared: &crate::test_tables::SHARED,
        catchment: &crate::test_tables::CATCHMENT,
        industry_type: crate::test_tables::unreachable1,
        set_industry_type: crate::test_tables::unreachable2,
        cleaning_pool: crate::test_tables::unreachable0,
        sign_valid: crate::test_tables::unreachable1,
        remove_sign: crate::test_tables::unreachable1,
        airport_maintenance: crate::test_tables::unreachable1,
    };
