/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/roadtypes.h`: all the roadtype-specific information is stored here.

use crate::industrytype::NativeVec;
use crate::palette_func::PC_BLACK;
use crate::road::{
    ROTSG_END, RoadTypeCursors, RoadTypeFlag, RoadTypeFlags, RoadTypeGuiSprites, RoadTypeInfo,
    RoadTypeStrings,
};
use crate::road_type::{RoadType, RoadTypeLabel, RoadTypes};
use crate::sprites::{
    SPR_CURSOR_AUTOROAD, SPR_CURSOR_AUTOTRAM, SPR_CURSOR_CONVERT_ROAD, SPR_CURSOR_CONVERT_TRAM,
    SPR_CURSOR_ROAD_DEPOT, SPR_CURSOR_ROAD_NESW, SPR_CURSOR_ROAD_NWSE, SPR_CURSOR_ROAD_TUNNEL,
    SPR_CURSOR_TRAMWAY_NESW, SPR_CURSOR_TRAMWAY_NWSE, SPR_IMG_AUTOROAD, SPR_IMG_AUTOTRAM,
    SPR_IMG_CONVERT_ROAD, SPR_IMG_CONVERT_TRAM, SPR_IMG_ROAD_DEPOT, SPR_IMG_ROAD_TUNNEL,
    SPR_IMG_ROAD_X_DIR, SPR_IMG_ROAD_Y_DIR, SPR_IMG_TRAMWAY_X_DIR, SPR_IMG_TRAMWAY_Y_DIR,
};
use crate::table::strings::{
    STR_BUY_VEHICLE_ROAD_VEHICLE_CAPTION, STR_BUY_VEHICLE_TRAM_VEHICLE_CAPTION,
    STR_ENGINE_PREVIEW_ROAD_VEHICLE, STR_ENGINE_PREVIEW_TRAM_VEHICLE,
    STR_ERROR_CAN_T_BUILD_BUS_STATION, STR_ERROR_CAN_T_BUILD_CARGO_TRAM_STATION,
    STR_ERROR_CAN_T_BUILD_PASSENGER_TRAM_STATION, STR_ERROR_CAN_T_BUILD_ROAD_DEPOT,
    STR_ERROR_CAN_T_BUILD_ROAD_HERE, STR_ERROR_CAN_T_BUILD_TRAM_DEPOT,
    STR_ERROR_CAN_T_BUILD_TRAMWAY_HERE, STR_ERROR_CAN_T_BUILD_TRUCK_STATION,
    STR_ERROR_CAN_T_CONVERT_ROAD, STR_ERROR_CAN_T_CONVERT_TRAMWAY,
    STR_ERROR_CAN_T_REMOVE_BUS_STATION, STR_ERROR_CAN_T_REMOVE_CARGO_TRAM_STATION,
    STR_ERROR_CAN_T_REMOVE_PASSENGER_TRAM_STATION, STR_ERROR_CAN_T_REMOVE_ROAD_FROM,
    STR_ERROR_CAN_T_REMOVE_TRAMWAY_FROM, STR_ERROR_CAN_T_REMOVE_TRUCK_STATION,
    STR_REPLACE_ROAD_VEHICLES, STR_REPLACE_TRAM_VEHICLES, STR_ROAD_MENU_ROAD_CONSTRUCTION,
    STR_ROAD_MENU_TRAM_CONSTRUCTION, STR_ROAD_NAME_ROAD, STR_ROAD_NAME_TRAM,
    STR_ROAD_TOOLBAR_ROAD_CONSTRUCTION_CAPTION, STR_ROAD_TOOLBAR_TRAM_CONSTRUCTION_CAPTION,
    STR_STATION_BUILD_BUS_ORIENTATION, STR_STATION_BUILD_BUS_ORIENTATION_TOOLTIP,
    STR_STATION_BUILD_CARGO_TRAM_ORIENTATION, STR_STATION_BUILD_CARGO_TRAM_ORIENTATION_TOOLTIP,
    STR_STATION_BUILD_PASSENGER_TRAM_ORIENTATION,
    STR_STATION_BUILD_PASSENGER_TRAM_ORIENTATION_TOOLTIP, STR_STATION_BUILD_TRUCK_ORIENTATION,
    STR_STATION_BUILD_TRUCK_ORIENTATION_TOOLTIP,
};
use crate::timer_game_calendar::CalendarTime;

/// `_original_roadtypes`: global Roadtype definition.
pub(crate) const ORIGINAL_ROADTYPES: [RoadTypeInfo; 2] = [
    /* Road */
    RoadTypeInfo {
        /* GUI sprites */
        gui_sprites: RoadTypeGuiSprites {
            build_x_road: SPR_IMG_ROAD_X_DIR,
            build_y_road: SPR_IMG_ROAD_Y_DIR,
            auto_road: SPR_IMG_AUTOROAD,
            build_depot: SPR_IMG_ROAD_DEPOT,
            build_tunnel: SPR_IMG_ROAD_TUNNEL,
            convert_road: SPR_IMG_CONVERT_ROAD,
        },
        cursor: RoadTypeCursors {
            road_swne: SPR_CURSOR_ROAD_NESW,
            road_nwse: SPR_CURSOR_ROAD_NWSE,
            autoroad: SPR_CURSOR_AUTOROAD,
            depot: SPR_CURSOR_ROAD_DEPOT,
            tunnel: SPR_CURSOR_ROAD_TUNNEL,
            convert_road: SPR_CURSOR_CONVERT_ROAD,
        },
        /* strings */
        strings: RoadTypeStrings {
            name: STR_ROAD_NAME_ROAD,
            toolbar_caption: STR_ROAD_TOOLBAR_ROAD_CONSTRUCTION_CAPTION,
            menu_text: STR_ROAD_MENU_ROAD_CONSTRUCTION,
            build_caption: STR_BUY_VEHICLE_ROAD_VEHICLE_CAPTION,
            replace_text: STR_REPLACE_ROAD_VEHICLES,
            new_engine: STR_ENGINE_PREVIEW_ROAD_VEHICLE,
            err_build_road: STR_ERROR_CAN_T_BUILD_ROAD_HERE,
            err_remove_road: STR_ERROR_CAN_T_REMOVE_ROAD_FROM,
            err_depot: STR_ERROR_CAN_T_BUILD_ROAD_DEPOT,
            err_build_station: [
                STR_ERROR_CAN_T_BUILD_BUS_STATION,
                STR_ERROR_CAN_T_BUILD_TRUCK_STATION,
            ],
            err_remove_station: [
                STR_ERROR_CAN_T_REMOVE_BUS_STATION,
                STR_ERROR_CAN_T_REMOVE_TRUCK_STATION,
            ],
            err_convert_road: STR_ERROR_CAN_T_CONVERT_ROAD,
            picker_title: [
                STR_STATION_BUILD_BUS_ORIENTATION,
                STR_STATION_BUILD_TRUCK_ORIENTATION,
            ],
            picker_tooltip: [
                STR_STATION_BUILD_BUS_ORIENTATION_TOOLTIP,
                STR_STATION_BUILD_TRUCK_ORIENTATION_TOOLTIP,
            ],
        },
        /* Powered roadtypes */
        powered_roadtypes: RoadTypes::from_element(RoadType::ROADTYPE_ROAD),
        /* flags */
        flags: RoadTypeFlags::from_element(RoadTypeFlag::TownBuild),
        /* cost multiplier */
        cost_multiplier: 8,
        /* maintenance cost multiplier */
        maintenance_multiplier: 16,
        /* max speed */
        max_speed: 0,
        /* road type label */
        label: RoadTypeLabel::ROADTYPE_LABEL_ROAD,
        /* alternate labels */
        alternate_labels: NativeVec::new(),
        /* map colour */
        map_colour: PC_BLACK,
        /* introduction date */
        introduction_date: CalendarTime::MIN_DATE,
        /* roadtypes required for this to be introduced */
        introduction_required_roadtypes: RoadTypes::EMPTY,
        /* introduction road types */
        introduces_roadtypes: RoadTypes::from_element(RoadType::ROADTYPE_ROAD),
        /* sort order */
        sorting_order: 0x07,
        grffile: [std::ptr::null(); ROTSG_END],
        group: [std::ptr::null(); ROTSG_END],
        badges: NativeVec::new(),
    },
    /* Electrified Tram */
    RoadTypeInfo {
        /* GUI sprites */
        gui_sprites: RoadTypeGuiSprites {
            build_x_road: SPR_IMG_TRAMWAY_X_DIR,
            build_y_road: SPR_IMG_TRAMWAY_Y_DIR,
            auto_road: SPR_IMG_AUTOTRAM,
            build_depot: SPR_IMG_ROAD_DEPOT,
            build_tunnel: SPR_IMG_ROAD_TUNNEL,
            convert_road: SPR_IMG_CONVERT_TRAM,
        },
        cursor: RoadTypeCursors {
            road_swne: SPR_CURSOR_TRAMWAY_NESW,
            road_nwse: SPR_CURSOR_TRAMWAY_NWSE,
            autoroad: SPR_CURSOR_AUTOTRAM,
            depot: SPR_CURSOR_ROAD_DEPOT,
            tunnel: SPR_CURSOR_ROAD_TUNNEL,
            convert_road: SPR_CURSOR_CONVERT_TRAM,
        },
        /* strings */
        strings: RoadTypeStrings {
            name: STR_ROAD_NAME_TRAM,
            toolbar_caption: STR_ROAD_TOOLBAR_TRAM_CONSTRUCTION_CAPTION,
            menu_text: STR_ROAD_MENU_TRAM_CONSTRUCTION,
            build_caption: STR_BUY_VEHICLE_TRAM_VEHICLE_CAPTION,
            replace_text: STR_REPLACE_TRAM_VEHICLES,
            new_engine: STR_ENGINE_PREVIEW_TRAM_VEHICLE,
            err_build_road: STR_ERROR_CAN_T_BUILD_TRAMWAY_HERE,
            err_remove_road: STR_ERROR_CAN_T_REMOVE_TRAMWAY_FROM,
            err_depot: STR_ERROR_CAN_T_BUILD_TRAM_DEPOT,
            err_build_station: [
                STR_ERROR_CAN_T_BUILD_PASSENGER_TRAM_STATION,
                STR_ERROR_CAN_T_BUILD_CARGO_TRAM_STATION,
            ],
            err_remove_station: [
                STR_ERROR_CAN_T_REMOVE_PASSENGER_TRAM_STATION,
                STR_ERROR_CAN_T_REMOVE_CARGO_TRAM_STATION,
            ],
            err_convert_road: STR_ERROR_CAN_T_CONVERT_TRAMWAY,
            picker_title: [
                STR_STATION_BUILD_PASSENGER_TRAM_ORIENTATION,
                STR_STATION_BUILD_CARGO_TRAM_ORIENTATION,
            ],
            picker_tooltip: [
                STR_STATION_BUILD_PASSENGER_TRAM_ORIENTATION_TOOLTIP,
                STR_STATION_BUILD_CARGO_TRAM_ORIENTATION_TOOLTIP,
            ],
        },
        /* Powered roadtypes */
        powered_roadtypes: RoadTypes::from_element(RoadType::ROADTYPE_TRAM),
        /* flags */
        flags: RoadTypeFlags::from_element(RoadTypeFlag::Catenary).set(RoadTypeFlag::NoHouses),
        /* cost multiplier */
        cost_multiplier: 16,
        /* maintenance cost multiplier */
        maintenance_multiplier: 24,
        /* max speed */
        max_speed: 0,
        /* road type label */
        label: RoadTypeLabel::ROADTYPE_LABEL_TRAM,
        /* alternate labels */
        alternate_labels: NativeVec::new(),
        /* map colour */
        map_colour: PC_BLACK,
        /* introduction date */
        introduction_date: CalendarTime::INVALID_DATE,
        /* roadtypes required for this to be introduced */
        introduction_required_roadtypes: RoadTypes::EMPTY,
        /* introduction road types */
        introduces_roadtypes: RoadTypes::from_element(RoadType::ROADTYPE_TRAM),
        /* sort order */
        sorting_order: 0x17,
        grffile: [std::ptr::null(); ROTSG_END],
        group: [std::ptr::null(); ROTSG_END],
        badges: NativeVec::new(),
    },
];
