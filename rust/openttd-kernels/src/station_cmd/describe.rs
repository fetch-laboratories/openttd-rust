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
use crate::industrytype::get_industry_spec;
use crate::map_func::World;
use crate::newgrf_airport::{self, AirportClass, AirportTileSpec};
use crate::newgrf_station::{StationClass, get_station_spec};
use crate::raw_field::read_field;
use crate::road_cmd::{describe_road_owners, describe_road_types};
use crate::services_assert::{not_reached, shared};
use crate::station_base::{AirportHangars, station_airport_get_spec};
use crate::station_map::{is_any_road_stop, is_hangar_in};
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

/// `FillTileDescRailStation`.
#[expect(unsafe_code, reason = "field-sized loads of the live spec")]
fn fill_tile_desc_rail_station(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let spec = get_station_spec(shared(), tile);

    if !spec.is_null() {
        td.station_class = StationClass::get(read_field!(spec, class_index)).name();
        td.station_name = read_field!(spec, name);

        if !read_field!(spec, grf_prop.grffile).is_null() {
            td.set_grf(read_field!(spec, grf_prop.grfid));
        }
    }

    td.set_rail_type(world, tile);
}

/// `FillTileDescAirport`.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the airport's and the tile's spec"
)]
fn fill_tile_desc_airport(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let r#as = station_airport_get_spec(BaseStation::get_by_tile(world, tile));
    td.airport_class = AirportClass::get(read_field!(r#as, class_index)).name();
    td.airport_name = read_field!(r#as, name);

    let ats = AirportTileSpec::get_by_tile(tile, newgrf_airport::runtime());
    td.airport_tile_name = read_field!(ats, name);

    if !read_field!(r#as, grf_prop.props.grffile).is_null() {
        td.set_grf(read_field!(r#as, grf_prop.props.grfid));
    } else if !read_field!(ats, grf_prop.props.grffile).is_null() {
        td.set_grf(read_field!(ats, grf_prop.props.grfid));
    }
}

/// `GetTileDesc_Station`.
#[expect(
    unsafe_code,
    reason = "field-sized loads of the live industry and its spec"
)]
pub(crate) fn get_tile_desc_station(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    td.owner[0] = world.owner(tile);
    td.build_date = base_station_base::build_date(BaseStation::get_by_tile(world, tile));

    if world.asserted(move |m| is_any_road_stop(m, tile)) {
        fill_tile_desc_road_stop(world, tile, td);
    }
    if world.has_station_rail(tile) {
        fill_tile_desc_rail_station(world, tile, td);
    }
    if world.is_airport(tile) {
        fill_tile_desc_airport(world, tile, td);
    }

    td.str = match world.get_station_type(tile) {
        StationType::Rail => STR_LAI_STATION_DESCRIPTION_RAILROAD_STATION,
        StationType::Airport => {
            if is_hangar_in(world, tile, newgrf_airport::runtime()) {
                STR_LAI_STATION_DESCRIPTION_AIRCRAFT_HANGAR
            } else {
                STR_LAI_STATION_DESCRIPTION_AIRPORT
            }
        }
        StationType::Truck => STR_LAI_STATION_DESCRIPTION_TRUCK_LOADING_AREA,
        StationType::Bus => STR_LAI_STATION_DESCRIPTION_BUS_STATION,
        StationType::Oilrig => {
            let i = base_station_base::industry(BaseStation::get_by_tile(world, tile));
            let is = get_industry_spec(read_field!(i, r#type));
            td.owner[0] = read_field!(i, owner);
            if !read_field!(is, grf_prop.props.grffile).is_null() {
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

/// `ClickTile_Station`.
#[expect(unsafe_code, reason = "reads the airport's spec in place")]
pub(crate) fn click_tile_station(world: &World<'_>, tile: TileIndex) -> bool {
    let bst = BaseStation::get_by_tile(world, tile);

    if base_station_base::facilities(bst).test(StationFacility::Waypoint) {
        show_waypoint_window(base_station_base::index(bst));
    } else if is_hangar_in(world, tile, newgrf_airport::runtime()) {
        let (airport, spec) = AirportHangars::of_station(bst, newgrf_airport::runtime());
        // SAFETY: A slot of the static array or the dummy constant, which no call below changes.
        let spec = unsafe { &*spec };
        let hangar = airport.get_hangar_tile(airport.get_hangar_num(tile, spec), spec);
        show_depot_window(hangar, VehicleType::VEH_AIRCRAFT);
    } else {
        show_station_view_window(base_station_base::index(bst));
    }
    true
}
