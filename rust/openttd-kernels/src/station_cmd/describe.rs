/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Describing station tiles, and clicks on them (`station_cmd.cpp`).
//!
//! Every entry runs under the game-state mutex on a station tile, whose station is live, and
//! copies the members it reads. The specs are those of the static tables of their modules.

use crate::base_station_base::{self, BaseStation};
use crate::engine::bindings::CargoGrfPropsSpec as _;
use crate::map_func::World;
use crate::newgrf_airport::{self, AirportClass, AirportSpec, AirportTileSpec};
use crate::newgrf_class::ClassSpec as _;
use crate::newgrf_station::{StationClass, StationSpec, station_spec_of};
use crate::raw_field::read_field;
use crate::road_cmd::{describe_road_owners, describe_road_types};
use crate::services_assert::not_reached;
use crate::station_base::AirportHangars;
use crate::station_map::is_any_road_stop;
use crate::station_type::{StationFacility, StationType};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_LAI_STATION_DESCRIPTION_AIRCRAFT_HANGAR, STR_LAI_STATION_DESCRIPTION_AIRPORT,
    STR_LAI_STATION_DESCRIPTION_BUOY, STR_LAI_STATION_DESCRIPTION_BUS_STATION,
    STR_LAI_STATION_DESCRIPTION_RAILROAD_STATION, STR_LAI_STATION_DESCRIPTION_SHIP_DOCK,
    STR_LAI_STATION_DESCRIPTION_TRUCK_LOADING_AREA, STR_LAI_STATION_DESCRIPTION_WAYPOINT,
};
use crate::tile_cmd::TileDesc;
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleType;
use crate::window_openers::{show_depot_window, show_station_view_window, show_waypoint_window};

/// `FillTileDescRoadStop`.
fn fill_tile_desc_road_stop(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let road_rt = world.get_road_type_road(tile);
    let tram_rt = world.get_road_type_tram(tile);
    let (road_owner, tram_owner) = describe_road_types(world, tile, road_rt, tram_rt, td);

    if world.is_drive_through_stop_tile(tile) {
        describe_road_owners(road_owner, tram_owner, td);
    }
}

/// `FillTileDescRailStation`, of the tile's station `bst`.
#[expect(unsafe_code, reason = "field-sized loads of the live spec")]
fn fill_tile_desc_rail_station(
    world: &World<'_>,
    tile: TileIndex,
    bst: *mut BaseStation,
    td: &mut TileDesc,
) {
    let spec = station_spec_of(world, tile, || bst);

    if !spec.is_null() {
        td.station_class = StationClass::get(StationSpec::class_index(spec)).name();
        td.station_name = read_field!(spec, name);

        let grf_prop = StationSpec::grf_prop_of(spec);
        if grf_prop.has_grf_file() {
            td.set_grf(grf_prop.grfid());
        }
    }

    td.set_rail_type(world, tile);
}

/// `FillTileDescAirport`, of the airport's spec.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the airport's and the tile's spec"
)]
fn fill_tile_desc_airport(tile: TileIndex, r#as: *const AirportSpec, td: &mut TileDesc) {
    td.airport_class = AirportClass::get(AirportSpec::class_index(r#as)).name();
    td.airport_name = read_field!(r#as, name);

    let ats = AirportTileSpec::get_by_tile(tile, newgrf_airport::runtime());
    td.airport_tile_name = read_field!(ats, name);

    // SAFETY: Specs of the live tables, which nothing writes during the call.
    let (as_has_file, ats_has_file) = unsafe {
        (
            (*r#as).grf_prop.has_grf_file(),
            (*ats).grf_prop.has_grf_file(),
        )
    };
    if as_has_file {
        td.set_grf(read_field!(r#as, grf_prop.props.grfid));
    } else if ats_has_file {
        td.set_grf(read_field!(ats, grf_prop.props.grfid));
    }
}

/// `GetTileDesc_Station`. The original looks the station up again in each part.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the live industry and its spec, and the airport's spec in place"
)]
pub(crate) fn get_tile_desc_station(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let bst = BaseStation::get_by_tile(world, tile);
    td.owner[0] = world.owner(tile);
    td.build_date = base_station_base::build_date(bst);

    if world.asserted(move |m| is_any_road_stop(m, tile)) {
        fill_tile_desc_road_stop(world, tile, td);
    }
    if world.has_station_rail(tile) {
        fill_tile_desc_rail_station(world, tile, bst, td);
    }

    td.str = match world.get_station_type(tile) {
        StationType::Rail => STR_LAI_STATION_DESCRIPTION_RAILROAD_STATION,
        StationType::Airport => {
            let (airport, spec) = AirportHangars::of_station(bst, newgrf_airport::runtime());
            fill_tile_desc_airport(tile, spec, td);

            // SAFETY: A slot of the static array or the dummy constant, which nothing writes.
            if airport.has_hangar_at(tile, unsafe { &*spec }) {
                STR_LAI_STATION_DESCRIPTION_AIRCRAFT_HANGAR
            } else {
                STR_LAI_STATION_DESCRIPTION_AIRPORT
            }
        }
        StationType::Truck => STR_LAI_STATION_DESCRIPTION_TRUCK_LOADING_AREA,
        StationType::Bus => STR_LAI_STATION_DESCRIPTION_BUS_STATION,
        StationType::Oilrig => {
            let i = base_station_base::industry(bst);
            let is = crate::industry::spec_of(i);
            td.owner[0] = read_field!(i, owner);
            // SAFETY: A spec of the live table, which nothing writes during the call.
            if unsafe { (*is).grf_prop.has_grf_file() } {
                td.set_grf(read_field!(is, grf_prop.props.grfid));
            }
            StringID::from_base(read_field!(is, name))
        }
        StationType::Dock => STR_LAI_STATION_DESCRIPTION_SHIP_DOCK,
        StationType::Buoy => STR_LAI_STATION_DESCRIPTION_BUOY,
        StationType::RailWaypoint | StationType::RoadWaypoint => {
            STR_LAI_STATION_DESCRIPTION_WAYPOINT
        }
        _ => not_reached(),
    };
}

/// `ClickTile_Station`. The original looks the station up again for `IsHangar` and the hangar.
pub(crate) fn click_tile_station(world: &World<'_>, tile: TileIndex) -> bool {
    let bst = BaseStation::get_by_tile(world, tile);

    if base_station_base::facilities(bst).test(StationFacility::Waypoint) {
        show_waypoint_window(base_station_base::index(bst));
    } else if let Some(hangar) = first_hangar_tile(world, tile, bst) {
        show_depot_window(hangar, VehicleType::VEH_AIRCRAFT);
    } else {
        show_station_view_window(base_station_base::index(bst));
    }
    true
}

/// `GetHangarTile(GetHangarNum(tile))` of the airport of `bst`, if `IsHangar(tile)`.
#[expect(unsafe_code, reason = "reads the airport's spec in place")]
fn first_hangar_tile(
    world: &World<'_>,
    tile: TileIndex,
    bst: *mut BaseStation,
) -> Option<TileIndex> {
    if !world.is_airport(tile) {
        return None;
    }
    let (airport, spec) = AirportHangars::of_station(bst, newgrf_airport::runtime());
    // SAFETY: A slot of the static array or the dummy constant, which nothing writes.
    let spec = unsafe { &*spec };
    let is_hangar = airport.has_hangar_at(tile, spec);
    is_hangar.then(|| airport.get_hangar_tile(airport.get_hangar_num(tile, spec), spec))
}
