/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/pricebase.h`: price bases.

use crate::economy_type::{Price, PriceCategory};
use crate::newgrf::{GrfSpecFeature, PriceBaseSpec};

/// Shorthand for one row.
const fn spec(
    start_price: i64,
    category: PriceCategory,
    grf_feature: GrfSpecFeature,
    fallback_price: Price,
) -> PriceBaseSpec {
    PriceBaseSpec {
        start_price,
        category,
        grf_feature,
        fallback_price,
    }
}

/// `_price_base_specs`: one row for each `Price` below `PR_END`.
#[rustfmt::skip]
pub(crate) static PRICE_BASE_SPECS: [PriceBaseSpec; Price::PR_END.to_underlying() as usize] = [
    spec(      100, PriceCategory::PCAT_NONE,         GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_STATION_VALUE
    spec(      100, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_RAIL
    spec(       95, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_ROAD
    spec(       65, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_SIGNALS
    spec(      275, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_BRIDGE
    spec(      600, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_DEPOT_TRAIN
    spec(      500, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_DEPOT_ROAD
    spec(      700, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_DEPOT_SHIP
    spec(      450, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_TUNNEL
    spec(      200, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_STATION_RAIL
    spec(      180, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_STATION_RAIL_LENGTH
    spec(      600, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_STATION_AIRPORT
    spec(      200, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_STATION_BUS
    spec(      200, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_STATION_TRUCK
    spec(      350, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_STATION_DOCK
    spec(  400_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_TRAINS,       Price::INVALID_PRICE),            // PR_BUILD_VEHICLE_TRAIN
    spec(    2_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_TRAINS,       Price::INVALID_PRICE),            // PR_BUILD_VEHICLE_WAGON
    spec(  700_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_AIRCRAFT,     Price::INVALID_PRICE),            // PR_BUILD_VEHICLE_AIRCRAFT
    spec(   14_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_ROADVEHICLES, Price::INVALID_PRICE),            // PR_BUILD_VEHICLE_ROAD
    spec(   65_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_SHIPS,        Price::INVALID_PRICE),            // PR_BUILD_VEHICLE_SHIP
    spec(       20, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_TREES
    spec(      250, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_TERRAFORM
    spec(       20, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_GRASS
    spec(       40, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_ROUGH
    spec(      200, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_ROCKS
    spec(      500, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_FIELDS
    spec(       20, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_TREES
    spec(      -70, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_RAIL
    spec(       10, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_SIGNALS
    spec(       50, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_BRIDGE
    spec(       80, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_DEPOT_TRAIN
    spec(       80, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_DEPOT_ROAD
    spec(       90, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_DEPOT_SHIP
    spec(       30, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_TUNNEL
    spec(   10_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_WATER
    spec(       50, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_STATION_RAIL
    spec(       30, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_STATION_AIRPORT
    spec(       50, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_STATION_BUS
    spec(       50, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_STATION_TRUCK
    spec(       55, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_STATION_DOCK
    spec(    1_600, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_HOUSE
    spec(       40, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_CLEAR_ROAD
    spec(    5_600, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_TRAINS,       Price::INVALID_PRICE),            // PR_RUNNING_TRAIN_STEAM
    spec(    5_200, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_TRAINS,       Price::INVALID_PRICE),            // PR_RUNNING_TRAIN_DIESEL
    spec(    4_800, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_TRAINS,       Price::INVALID_PRICE),            // PR_RUNNING_TRAIN_ELECTRIC
    spec(    9_600, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_AIRCRAFT,     Price::INVALID_PRICE),            // PR_RUNNING_AIRCRAFT
    spec(    1_600, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_ROADVEHICLES, Price::INVALID_PRICE),            // PR_RUNNING_ROADVEH
    spec(    5_600, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_SHIPS,        Price::INVALID_PRICE),            // PR_RUNNING_SHIP
    spec(1_000_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::INVALID_PRICE),            // PR_BUILD_INDUSTRY
    spec(    1_600, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_HOUSE),           // PR_CLEAR_INDUSTRY
    spec(       40, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_OBJECTS,      Price::PR_CLEAR_ROUGH),           // PR_BUILD_OBJECT
    spec(       40, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_OBJECTS,      Price::PR_CLEAR_ROUGH),           // PR_CLEAR_OBJECT
    spec(      600, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_BUILD_DEPOT_TRAIN),     // PR_BUILD_WAYPOINT_RAIL
    spec(       80, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_DEPOT_TRAIN),     // PR_CLEAR_WAYPOINT_RAIL
    spec(      350, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_BUILD_STATION_DOCK),    // PR_BUILD_WAYPOINT_BUOY
    spec(       50, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_STATION_TRUCK),   // PR_CLEAR_WAYPOINT_BUOY
    spec(1_000_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_BUILD_INDUSTRY),        // PR_TOWN_ACTION
    spec(      250, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_TERRAFORM),             // PR_BUILD_FOUNDATION
    spec(8_000_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_BUILD_INDUSTRY),        // PR_BUILD_INDUSTRY_RAW
    spec(1_000_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_BUILD_INDUSTRY),        // PR_BUILD_TOWN
    spec(    5_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_WATER),           // PR_BUILD_CANAL
    spec(    5_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_WATER),           // PR_CLEAR_CANAL
    spec(   10_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_WATER),           // PR_BUILD_AQUEDUCT
    spec(    2_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_BRIDGE),          // PR_CLEAR_AQUEDUCT
    spec(    7_500, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_WATER),           // PR_BUILD_LOCK
    spec(    2_000, PriceCategory::PCAT_CONSTRUCTION, GrfSpecFeature::GSF_END,          Price::PR_CLEAR_WATER),           // PR_CLEAR_LOCK
    spec(       10, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_END,          Price::PR_BUILD_RAIL),            // PR_INFRASTRUCTURE_RAIL
    spec(       10, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_END,          Price::PR_BUILD_ROAD),            // PR_INFRASTRUCTURE_ROAD
    spec(        8, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_END,          Price::PR_BUILD_CANAL),           // PR_INFRASTRUCTURE_WATER
    spec(      100, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_END,          Price::PR_STATION_VALUE),         // PR_INFRASTRUCTURE_STATION
    spec(    5_000, PriceCategory::PCAT_RUNNING,      GrfSpecFeature::GSF_END,          Price::PR_BUILD_STATION_AIRPORT), // PR_INFRASTRUCTURE_AIRPORT
];
