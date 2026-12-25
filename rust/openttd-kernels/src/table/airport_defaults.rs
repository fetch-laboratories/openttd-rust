/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/airport_defaults.h`: tables with default values for airports and airport tiles.

use crate::airport::{
    AIRPORTFTA_CITY, AIRPORTFTA_COMMUTER, AIRPORTFTA_COUNTRY, AIRPORTFTA_DUMMY,
    AIRPORTFTA_HELIDEPOT, AIRPORTFTA_HELIPORT, AIRPORTFTA_HELISTATION, AIRPORTFTA_INTERCONTINENTAL,
    AIRPORTFTA_INTERNATIONAL, AIRPORTFTA_METROPOLITAN, AIRPORTFTA_OILRIG, AirportTypes,
};
use crate::direction_type::Direction;
use crate::industrytype::{NativeSpan, NativeVec, SubstituteProps};
use crate::map_type::TileIndexDiffC;
use crate::newgrf_airport::{
    AirportClassID, AirportSpec, AirportTileLayout, AirportTileTable, TTDPAirportType,
};
use crate::sprites::{
    SPR_AIRPORT_PREVIEW_COMMUTER, SPR_AIRPORT_PREVIEW_HELIDEPOT, SPR_AIRPORT_PREVIEW_HELIPORT,
    SPR_AIRPORT_PREVIEW_HELISTATION, SPR_AIRPORT_PREVIEW_INTERCONTINENTAL,
    SPR_AIRPORT_PREVIEW_INTERNATIONAL, SPR_AIRPORT_PREVIEW_LARGE, SPR_AIRPORT_PREVIEW_METROPOLITAN,
    SPR_AIRPORT_PREVIEW_SMALL,
};
use crate::station_map::StationGfx;
use crate::table::airport_movement::{
    AIRPORT_DEPOTS_CITY, AIRPORT_DEPOTS_COMMUTER, AIRPORT_DEPOTS_COUNTRY, AIRPORT_DEPOTS_HELIDEPOT,
    AIRPORT_DEPOTS_HELISTATION, AIRPORT_DEPOTS_INTERCONTINENTAL, AIRPORT_DEPOTS_INTERNATIONAL,
    AIRPORT_DEPOTS_METROPOLITAN,
};
use crate::table::airporttile_ids::AirportTiles;
use crate::table::strings::{
    STR_AIRPORT_CITY, STR_AIRPORT_COMMUTER, STR_AIRPORT_HELIDEPOT, STR_AIRPORT_HELIPORT,
    STR_AIRPORT_HELISTATION, STR_AIRPORT_INTERCONTINENTAL, STR_AIRPORT_INTERNATIONAL,
    STR_AIRPORT_METRO, STR_AIRPORT_SMALL, STR_NULL,
};
use crate::timer_game_calendar::{CalendarTime, CalendarYear};

/// Definition of an airport tiles layout, a row `MK(x, y, m)` for each tile: the offsets x and y
/// of the tile and its `StationGfx`.
macro_rules! airport_tile_table {
    {$(MK($x:literal, $y:literal, $m:ident)),+ $(,)?} => {
        &[$(AirportTileTable {
            ti: TileIndexDiffC { x: $x, y: $y },
            gfx: StationGfx::from_base(AirportTiles::$m.to_underlying()),
        }),+]
    };
}
/// Tiles for Country Airfield (small)
const TILE_TABLE_COUNTRY_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_SMALL_BUILDING_1),
    MK(1, 0, APT_SMALL_BUILDING_2),
    MK(2, 0, APT_SMALL_BUILDING_3),
    MK(3, 0, APT_SMALL_DEPOT_SE),
    MK(0, 1, APT_GRASS_FENCE_NE_FLAG),
    MK(1, 1, APT_GRASS_1),
    MK(2, 1, APT_GRASS_2),
    MK(3, 1, APT_GRASS_FENCE_SW),
    MK(0, 2, APT_RUNWAY_SMALL_FAR_END),
    MK(1, 2, APT_RUNWAY_SMALL_MIDDLE),
    MK(2, 2, APT_RUNWAY_SMALL_MIDDLE),
    MK(3, 2, APT_RUNWAY_SMALL_NEAR_END),
};

const TILE_TABLE_COUNTRY: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_COUNTRY_0, Direction::DIR_N)];

/// Tiles for Commuter Airfield (small)
const TILE_TABLE_COMMUTER_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_TOWER),
    MK(1, 0, APT_BUILDING_3),
    MK(2, 0, APT_HELIPAD_2_FENCE_NW),
    MK(3, 0, APT_HELIPAD_2_FENCE_NW),
    MK(4, 0, APT_DEPOT_SE),
    MK(0, 1, APT_APRON_FENCE_NE),
    MK(1, 1, APT_APRON),
    MK(2, 1, APT_APRON),
    MK(3, 1, APT_APRON),
    MK(4, 1, APT_APRON_FENCE_SW),
    MK(0, 2, APT_APRON_FENCE_NE),
    MK(1, 2, APT_STAND),
    MK(2, 2, APT_STAND),
    MK(3, 2, APT_STAND),
    MK(4, 2, APT_APRON_FENCE_SW),
    MK(0, 3, APT_RUNWAY_END_FENCE_SE),
    MK(1, 3, APT_RUNWAY_2),
    MK(2, 3, APT_RUNWAY_2),
    MK(3, 3, APT_RUNWAY_2),
    MK(4, 3, APT_RUNWAY_END_FENCE_SE),
};

const TILE_TABLE_COMMUTER: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_COMMUTER_0, Direction::DIR_N)];

/// Tiles for City Airport (large)
const TILE_TABLE_CITY_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_BUILDING_1),
    MK(1, 0, APT_APRON_FENCE_NW),
    MK(2, 0, APT_STAND_1),
    MK(3, 0, APT_APRON_FENCE_NW),
    MK(4, 0, APT_APRON_FENCE_NW),
    MK(5, 0, APT_DEPOT_SE),
    MK(0, 1, APT_BUILDING_2),
    MK(1, 1, APT_PIER),
    MK(2, 1, APT_ROUND_TERMINAL),
    MK(3, 1, APT_STAND_PIER_NE),
    MK(4, 1, APT_APRON),
    MK(5, 1, APT_APRON_FENCE_SW),
    MK(0, 2, APT_BUILDING_3),
    MK(1, 2, APT_STAND),
    MK(2, 2, APT_PIER_NW_NE),
    MK(3, 2, APT_APRON_S),
    MK(4, 2, APT_APRON_HOR),
    MK(5, 2, APT_APRON_N_FENCE_SW),
    MK(0, 3, APT_RADIO_TOWER_FENCE_NE),
    MK(1, 3, APT_APRON_W),
    MK(2, 3, APT_APRON_VER_CROSSING_S),
    MK(3, 3, APT_APRON_HOR_CROSSING_E),
    MK(4, 3, APT_ARPON_N),
    MK(5, 3, APT_TOWER_FENCE_SW),
    MK(0, 4, APT_EMPTY_FENCE_NE),
    MK(1, 4, APT_APRON_S),
    MK(2, 4, APT_APRON_HOR_CROSSING_W),
    MK(3, 4, APT_APRON_VER_CROSSING_N),
    MK(4, 4, APT_APRON_E),
    MK(5, 4, APT_RADAR_GRASS_FENCE_SW),
    MK(0, 5, APT_RUNWAY_END_FENCE_SE),
    MK(1, 5, APT_RUNWAY_1),
    MK(2, 5, APT_RUNWAY_2),
    MK(3, 5, APT_RUNWAY_3),
    MK(4, 5, APT_RUNWAY_4),
    MK(5, 5, APT_RUNWAY_END_FENCE_SE),
};

const TILE_TABLE_CITY: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_CITY_0, Direction::DIR_N)];

/// Tiles for Metropolitan Airport (large) - 2 runways
const TILE_TABLE_METROPOLITAN_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_BUILDING_1),
    MK(1, 0, APT_APRON_FENCE_NW),
    MK(2, 0, APT_STAND_1),
    MK(3, 0, APT_APRON_FENCE_NW),
    MK(4, 0, APT_APRON_FENCE_NW),
    MK(5, 0, APT_DEPOT_SE),
    MK(0, 1, APT_BUILDING_2),
    MK(1, 1, APT_PIER),
    MK(2, 1, APT_ROUND_TERMINAL),
    MK(3, 1, APT_STAND_PIER_NE),
    MK(4, 1, APT_APRON),
    MK(5, 1, APT_APRON_FENCE_SW),
    MK(0, 2, APT_BUILDING_3),
    MK(1, 2, APT_STAND),
    MK(2, 2, APT_PIER_NW_NE),
    MK(3, 2, APT_APRON_S),
    MK(4, 2, APT_APRON_HOR),
    MK(5, 2, APT_APRON_N_FENCE_SW),
    MK(0, 3, APT_RADAR_FENCE_NE),
    MK(1, 3, APT_APRON),
    MK(2, 3, APT_APRON),
    MK(3, 3, APT_APRON),
    MK(4, 3, APT_APRON),
    MK(5, 3, APT_TOWER_FENCE_SW),
    MK(0, 4, APT_RUNWAY_END),
    MK(1, 4, APT_RUNWAY_5),
    MK(2, 4, APT_RUNWAY_5),
    MK(3, 4, APT_RUNWAY_5),
    MK(4, 4, APT_RUNWAY_5),
    MK(5, 4, APT_RUNWAY_END),
    MK(0, 5, APT_RUNWAY_END_FENCE_SE),
    MK(1, 5, APT_RUNWAY_2),
    MK(2, 5, APT_RUNWAY_2),
    MK(3, 5, APT_RUNWAY_2),
    MK(4, 5, APT_RUNWAY_2),
    MK(5, 5, APT_RUNWAY_END_FENCE_SE),
};

const TILE_TABLE_METROPOLITAN: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_METROPOLITAN_0, Direction::DIR_N)];

/// Tiles for International Airport (large) - 2 runways
const TILE_TABLE_INTERNATIONAL_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_RUNWAY_END_FENCE_NW),
    MK(1, 0, APT_RUNWAY_FENCE_NW),
    MK(2, 0, APT_RUNWAY_FENCE_NW),
    MK(3, 0, APT_RUNWAY_FENCE_NW),
    MK(4, 0, APT_RUNWAY_FENCE_NW),
    MK(5, 0, APT_RUNWAY_FENCE_NW),
    MK(6, 0, APT_RUNWAY_END_FENCE_NW),
    MK(0, 1, APT_RADIO_TOWER_FENCE_NE),
    MK(1, 1, APT_APRON),
    MK(2, 1, APT_APRON),
    MK(3, 1, APT_APRON),
    MK(4, 1, APT_APRON),
    MK(5, 1, APT_APRON),
    MK(6, 1, APT_DEPOT_SE),
    MK(0, 2, APT_BUILDING_3),
    MK(1, 2, APT_APRON),
    MK(2, 2, APT_STAND),
    MK(3, 2, APT_BUILDING_2),
    MK(4, 2, APT_STAND),
    MK(5, 2, APT_APRON),
    MK(6, 2, APT_APRON_FENCE_SW),
    MK(0, 3, APT_DEPOT_SE),
    MK(1, 3, APT_APRON),
    MK(2, 3, APT_STAND),
    MK(3, 3, APT_BUILDING_2),
    MK(4, 3, APT_STAND),
    MK(5, 3, APT_APRON),
    MK(6, 3, APT_HELIPAD_1),
    MK(0, 4, APT_APRON_FENCE_NE),
    MK(1, 4, APT_APRON),
    MK(2, 4, APT_STAND),
    MK(3, 4, APT_TOWER),
    MK(4, 4, APT_STAND),
    MK(5, 4, APT_APRON),
    MK(6, 4, APT_HELIPAD_1),
    MK(0, 5, APT_APRON_FENCE_NE),
    MK(1, 5, APT_APRON),
    MK(2, 5, APT_APRON),
    MK(3, 5, APT_APRON),
    MK(4, 5, APT_APRON),
    MK(5, 5, APT_APRON),
    MK(6, 5, APT_RADAR_FENCE_SW),
    MK(0, 6, APT_RUNWAY_END_FENCE_SE),
    MK(1, 6, APT_RUNWAY_2),
    MK(2, 6, APT_RUNWAY_2),
    MK(3, 6, APT_RUNWAY_2),
    MK(4, 6, APT_RUNWAY_2),
    MK(5, 6, APT_RUNWAY_2),
    MK(6, 6, APT_RUNWAY_END_FENCE_SE),
};

const TILE_TABLE_INTERNATIONAL: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_INTERNATIONAL_0, Direction::DIR_N)];

/// Tiles for International Airport (large) - 2 runways
const TILE_TABLE_INTERCONTINENTAL_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_RADAR_FENCE_NE),
    MK(1, 0, APT_RUNWAY_END_FENCE_NE_NW),
    MK(2, 0, APT_RUNWAY_FENCE_NW),
    MK(3, 0, APT_RUNWAY_FENCE_NW),
    MK(4, 0, APT_RUNWAY_FENCE_NW),
    MK(5, 0, APT_RUNWAY_FENCE_NW),
    MK(6, 0, APT_RUNWAY_FENCE_NW),
    MK(7, 0, APT_RUNWAY_FENCE_NW),
    MK(8, 0, APT_RUNWAY_END_FENCE_NW_SW),
    MK(0, 1, APT_RUNWAY_END_FENCE_NE_NW),
    MK(1, 1, APT_RUNWAY_2),
    MK(2, 1, APT_RUNWAY_2),
    MK(3, 1, APT_RUNWAY_2),
    MK(4, 1, APT_RUNWAY_2),
    MK(5, 1, APT_RUNWAY_2),
    MK(6, 1, APT_RUNWAY_2),
    MK(7, 1, APT_RUNWAY_END_FENCE_SE_SW),
    MK(8, 1, APT_APRON_FENCE_NE_SW),
    MK(0, 2, APT_APRON_FENCE_NE_SW),
    MK(1, 2, APT_EMPTY),
    MK(2, 2, APT_APRON_FENCE_NE),
    MK(3, 2, APT_APRON),
    MK(4, 2, APT_APRON),
    MK(5, 2, APT_APRON),
    MK(6, 2, APT_APRON),
    MK(7, 2, APT_RADIO_TOWER_FENCE_NE),
    MK(8, 2, APT_APRON_FENCE_NE_SW),
    MK(0, 3, APT_APRON_FENCE_NE),
    MK(1, 3, APT_APRON_HALF_EAST),
    MK(2, 3, APT_APRON_FENCE_NE),
    MK(3, 3, APT_TOWER),
    MK(4, 3, APT_HELIPAD_2),
    MK(5, 3, APT_HELIPAD_2),
    MK(6, 3, APT_APRON),
    MK(7, 3, APT_APRON_FENCE_NW),
    MK(8, 3, APT_APRON_FENCE_SW),
    MK(0, 4, APT_APRON_FENCE_NE),
    MK(1, 4, APT_APRON),
    MK(2, 4, APT_APRON),
    MK(3, 4, APT_STAND),
    MK(4, 4, APT_BUILDING_1),
    MK(5, 4, APT_STAND),
    MK(6, 4, APT_APRON),
    MK(7, 4, APT_LOW_BUILDING),
    MK(8, 4, APT_DEPOT_SE),
    MK(0, 5, APT_DEPOT_SE),
    MK(1, 5, APT_LOW_BUILDING),
    MK(2, 5, APT_APRON),
    MK(3, 5, APT_STAND),
    MK(4, 5, APT_BUILDING_2),
    MK(5, 5, APT_STAND),
    MK(6, 5, APT_APRON),
    MK(7, 5, APT_APRON),
    MK(8, 5, APT_APRON_FENCE_SW),
    MK(0, 6, APT_APRON_FENCE_NE),
    MK(1, 6, APT_APRON),
    MK(2, 6, APT_APRON),
    MK(3, 6, APT_STAND),
    MK(4, 6, APT_BUILDING_3),
    MK(5, 6, APT_STAND),
    MK(6, 6, APT_APRON),
    MK(7, 6, APT_APRON),
    MK(8, 6, APT_APRON_FENCE_SW),
    MK(0, 7, APT_APRON_FENCE_NE),
    MK(1, 7, APT_APRON_FENCE_SE),
    MK(2, 7, APT_APRON),
    MK(3, 7, APT_STAND),
    MK(4, 7, APT_ROUND_TERMINAL),
    MK(5, 7, APT_STAND),
    MK(6, 7, APT_APRON_FENCE_SW),
    MK(7, 7, APT_APRON_HALF_WEST),
    MK(8, 7, APT_APRON_FENCE_SW),
    MK(0, 8, APT_APRON_FENCE_NE),
    MK(1, 8, APT_GRASS_FENCE_NE_FLAG_2),
    MK(2, 8, APT_APRON_FENCE_NE),
    MK(3, 8, APT_APRON),
    MK(4, 8, APT_APRON),
    MK(5, 8, APT_APRON),
    MK(6, 8, APT_APRON_FENCE_SW),
    MK(7, 8, APT_EMPTY),
    MK(8, 8, APT_APRON_FENCE_NE_SW),
    MK(0, 9, APT_APRON_FENCE_NE),
    MK(1, 9, APT_RUNWAY_END_FENCE_NE_NW),
    MK(2, 9, APT_RUNWAY_FENCE_NW),
    MK(3, 9, APT_RUNWAY_FENCE_NW),
    MK(4, 9, APT_RUNWAY_FENCE_NW),
    MK(5, 9, APT_RUNWAY_FENCE_NW),
    MK(6, 9, APT_RUNWAY_FENCE_NW),
    MK(7, 9, APT_RUNWAY_FENCE_NW),
    MK(8, 9, APT_RUNWAY_END_FENCE_SE_SW),
    MK(0, 10, APT_RUNWAY_END_FENCE_NE_SE),
    MK(1, 10, APT_RUNWAY_2),
    MK(2, 10, APT_RUNWAY_2),
    MK(3, 10, APT_RUNWAY_2),
    MK(4, 10, APT_RUNWAY_2),
    MK(5, 10, APT_RUNWAY_2),
    MK(6, 10, APT_RUNWAY_2),
    MK(7, 10, APT_RUNWAY_END_FENCE_SE_SW),
    MK(8, 10, APT_EMPTY),
};

const TILE_TABLE_INTERCONTINENTAL: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_INTERCONTINENTAL_0, Direction::DIR_N)];

/// Tiles for Heliport
const TILE_TABLE_HELIPORT_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_HELIPORT),
};

const TILE_TABLE_HELIPORT: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_HELIPORT_0, Direction::DIR_N)];

/// Tiles for Helidepot
const TILE_TABLE_HELIDEPOT_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_LOW_BUILDING_FENCE_N),
    MK(1, 0, APT_DEPOT_SE),
    MK(0, 1, APT_HELIPAD_2_FENCE_NE_SE),
    MK(1, 1, APT_APRON_FENCE_SE_SW),
};

const TILE_TABLE_HELIDEPOT: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_HELIDEPOT_0, Direction::DIR_N)];

/// Tiles for Helistation
const TILE_TABLE_HELISTATION_0: &[AirportTileTable] = airport_tile_table! {
    MK(0, 0, APT_DEPOT_SE),
    MK(1, 0, APT_LOW_BUILDING_FENCE_NW),
    MK(2, 0, APT_HELIPAD_3_FENCE_NW),
    MK(3, 0, APT_HELIPAD_3_FENCE_NW_SW),
    MK(0, 1, APT_APRON_FENCE_NE_SE),
    MK(1, 1, APT_APRON_FENCE_SE),
    MK(2, 1, APT_APRON_FENCE_SE),
    MK(3, 1, APT_HELIPAD_3_FENCE_SE_SW),
};

const TILE_TABLE_HELISTATION: &[(&[AirportTileTable], Direction)] =
    &[(TILE_TABLE_HELISTATION_0, Direction::DIR_N)];

/// `AT_INVALID`, as the `uint16_t` a substitute ID takes.
#[expect(clippy::cast_lossless, reason = "u16::from is not const")]
const AT_INVALID: u16 = AirportTypes::AT_INVALID.to_underlying() as u16;

/// General `AirportSpec` definition.
macro_rules! as_generic {
    (
        $fsm:ident, $layouts:expr, $depots:expr, $size_x:expr, $size_y:expr, $noise:expr,
        $catchment:expr, $min_year:expr, $max_year:expr, $maint_cost:expr, $ttdpatch_type:ident,
        $class_id:ident, $name:expr, $preview:expr, $enabled:expr
    ) => {
        AirportSpec {
            class_index: AirportClassID::$class_id,
            index: 0,
            fsm: Some(&$fsm),
            layouts: $layouts,
            depots: NativeSpan::of($depots),
            size_x: $size_x,
            size_y: $size_y,
            noise_level: $noise,
            catchment: $catchment,
            min_year: $min_year,
            max_year: $max_year,
            name: $name,
            ttd_airport_type: TTDPAirportType::$ttdpatch_type,
            preview_sprite: $preview,
            maintenance_cost: $maint_cost,
            enabled: $enabled,
            grf_prop: SubstituteProps::new(AT_INVALID),
            badges: NativeVec::new(),
        }
    };
}

/// The rows of `_origin_airport_specs`: `AS` names the state machine, the layouts and the depots
/// of an airport, which has none where the original writes `AS_ND`, then the arguments of the
/// original's macro; `AS_GENERIC` takes that macro's arguments.
macro_rules! airport_specs {
    {$($kind:ident($($argument:tt)*)),+ $(,)?} => {
        [$(airport_specs!(@$kind $($argument)*)),+]
    };
    (@AS
        $fsm:ident, $layouts:ident, $depots:expr, $size_x:literal, $size_y:literal,
        $min_year:literal, $max_year:ident, $catchment:literal, $noise:literal,
        $maint_cost:literal, $ttdpatch_type:ident, $class_id:ident, $name:ident, $preview:ident
    ) => {
        as_generic!(
            $fsm, origin_layouts($layouts), $depots, $size_x, $size_y, $noise, $catchment,
            CalendarYear::from_base($min_year), $max_year, $maint_cost, $ttdpatch_type, $class_id,
            $name, $preview, true
        )
    };
    (@AS_GENERIC $($argument:tt)*) => {
        as_generic!($($argument)*)
    };
}

/// A layout table as the vectors of a spec, which the spec owns.
fn origin_layouts(layouts: &[(&[AirportTileTable], Direction)]) -> NativeVec<AirportTileLayout> {
    NativeVec::from_vec(
        layouts
            .iter()
            .map(|&(tiles, rotation)| AirportTileLayout {
                tiles: NativeVec::from_vec(tiles.to_vec()),
                rotation,
            })
            .collect(),
    )
}

/// `_origin_airport_specs`: the original airports.
pub(crate) fn origin_airport_specs()
-> [AirportSpec; AirportTypes::NEW_AIRPORT_OFFSET.to_underlying() as usize] {
    const Y1959: CalendarYear = CalendarYear::from_base(1959);
    const MAX_YEAR: CalendarYear = CalendarTime::MAX_YEAR;
    const YEAR_0: CalendarYear = CalendarYear::from_base(0);
    /* The helidepot and helistation have ATP_TTDP_SMALL because they are at ground level */
    airport_specs! {
        AS(AIRPORTFTA_COUNTRY,          TILE_TABLE_COUNTRY,          AIRPORT_DEPOTS_COUNTRY,          4, 3,     0,    Y1959,  4,  3,  7, ATP_TTDP_SMALL,    APC_SMALL,    STR_AIRPORT_SMALL,            SPR_AIRPORT_PREVIEW_SMALL),
        AS(AIRPORTFTA_CITY,             TILE_TABLE_CITY,             AIRPORT_DEPOTS_CITY,             6, 6,  1955, MAX_YEAR,  5,  5, 24, ATP_TTDP_LARGE,    APC_LARGE,    STR_AIRPORT_CITY,             SPR_AIRPORT_PREVIEW_LARGE),
        AS(AIRPORTFTA_HELIPORT,         TILE_TABLE_HELIPORT,         &[],                             1, 1,  1963, MAX_YEAR,  4,  1,  4, ATP_TTDP_HELIPORT, APC_HELIPORT, STR_AIRPORT_HELIPORT,         SPR_AIRPORT_PREVIEW_HELIPORT),
        AS(AIRPORTFTA_METROPOLITAN,     TILE_TABLE_METROPOLITAN,     AIRPORT_DEPOTS_METROPOLITAN,     6, 6,  1980, MAX_YEAR,  6,  8, 28, ATP_TTDP_LARGE,    APC_LARGE,    STR_AIRPORT_METRO,            SPR_AIRPORT_PREVIEW_METROPOLITAN),
        AS(AIRPORTFTA_INTERNATIONAL,    TILE_TABLE_INTERNATIONAL,    AIRPORT_DEPOTS_INTERNATIONAL,    7, 7,  1990, MAX_YEAR,  8, 17, 42, ATP_TTDP_LARGE,    APC_HUB,      STR_AIRPORT_INTERNATIONAL,    SPR_AIRPORT_PREVIEW_INTERNATIONAL),
        AS(AIRPORTFTA_COMMUTER,         TILE_TABLE_COMMUTER,         AIRPORT_DEPOTS_COMMUTER,         5, 4,  1983, MAX_YEAR,  4,  4, 20, ATP_TTDP_SMALL,    APC_SMALL,    STR_AIRPORT_COMMUTER,         SPR_AIRPORT_PREVIEW_COMMUTER),
        AS(AIRPORTFTA_HELIDEPOT,        TILE_TABLE_HELIDEPOT,        AIRPORT_DEPOTS_HELIDEPOT,        2, 2,  1976, MAX_YEAR,  4,  2,  7, ATP_TTDP_SMALL,    APC_HELIPORT, STR_AIRPORT_HELIDEPOT,        SPR_AIRPORT_PREVIEW_HELIDEPOT),
        AS(AIRPORTFTA_INTERCONTINENTAL, TILE_TABLE_INTERCONTINENTAL, AIRPORT_DEPOTS_INTERCONTINENTAL, 9, 11, 2002, MAX_YEAR, 10, 25, 72, ATP_TTDP_LARGE,    APC_HUB,      STR_AIRPORT_INTERCONTINENTAL, SPR_AIRPORT_PREVIEW_INTERCONTINENTAL),
        AS(AIRPORTFTA_HELISTATION,      TILE_TABLE_HELISTATION,      AIRPORT_DEPOTS_HELISTATION,      4, 2,  1980, MAX_YEAR,  4,  3, 14, ATP_TTDP_SMALL,    APC_HELIPORT, STR_AIRPORT_HELISTATION,      SPR_AIRPORT_PREVIEW_HELISTATION),
        AS_GENERIC(AIRPORTFTA_OILRIG, NativeVec::new(), &[], 1, 1, 0, 4, YEAR_0, YEAR_0, 0, ATP_TTDP_OILRIG, APC_HELIPORT, STR_NULL, 0, false),
    }
}

/// `_dummy_airport_spec`.
pub(crate) const DUMMY_AIRPORT_SPEC: AirportSpec = as_generic!(
    AIRPORTFTA_DUMMY,
    NativeVec::new(),
    &[],
    0,
    0,
    0,
    0,
    CalendarTime::MIN_YEAR,
    CalendarTime::MIN_YEAR,
    0,
    ATP_TTDP_LARGE,
    APC_BEGIN,
    STR_NULL,
    0,
    false
);
