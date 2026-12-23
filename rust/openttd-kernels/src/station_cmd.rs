/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Station and waypoint construction, joining, naming, and removal policy (`src/station_cmd.cpp`).
//!
//! Covers station command execution plus docking-tile and oil-rig hooks called from `src/water_cmd.cpp`.
//!
//! Rust owns command validation, joining and spread rules, naming search (`SignSearch`), airport
//! open/close and noise calculation, rail/road/airport/dock/oil-rig build and removal flows
//! (`CmdBuildRailStation`, `CmdBuildRoadStop`, `CmdRemoveRoadStop`, `CmdBuildDock`,
//! `CmdRemoveFromRailWaypoint`, `CmdRemoveFromRailStation`), docking-tile updates
//! (`update_station_docking_tiles`, `remove_docking_tile`, `check_possible_docking`, `check_for_docking_tile`),
//! and tile callbacks (`clear_tile_station`, `terraform_tile_station`,
//! `change_tile_owner_station`). Submodule `waypoint` owns waypoint command policy.
//!
//! `CommandServicesTable` bundles shared, station (`World`), rail (`RailCommandServices`),
//! cost/command, authority (`AuthorityServices`), `Links`, lifecycle, rail-association, and
//! native station/spec accessors; `Ctx<'_>` wraps one entry's table. Support types include
//! `StationNaming`, `BridgeSpan`, `SpecIndex`, `TileIterator` and `AirportTile`, one
//! entry of an airport layout's tiles. `StationSpec` (`crate::newgrf_station`), `RoadStopSpec`
//! (`crate::newgrf_roadstop`), `AirportSpec` (`crate::newgrf_airport`) and `GRFFile`
//! (`crate::newgrf`) records live in Rust and are viewed in place by C++; airport specs are read
//! field by field from their static slots. Native C++ retains `BaseStation`/`Station` shells and
//! pools, canonical tile map storage (read via `Map` and `read_field`), the default airport
//! tables, and command result slots.
//!
//! The `extern "C"` exports (`openttd_rust_station_*`) have no module-level mutable statics.
//! Calls execute synchronously under the game-state mutex with live shells, specs, and immutable
//! process-lifetime service tables; no Rust borrow may survive a callback, nested command, or
//! station lifecycle change.
#![allow(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::if_not_else,
    clippy::too_many_lines,
    clippy::too_many_arguments
)]
use crate::airport::{AirportMovementStates, AirportTypes};
use crate::base_station_base::{self, StationRectMode};
use crate::bitmath_func::find_first_bit;
use crate::bitmath_func::{gb, has_bit};
use crate::cargo_type::CargoType;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_base::CompanyInfrastructure;
use crate::company_type::{CompanyID, Owner};
use crate::debug::debug;
use crate::depot_func::can_build_depot_by_tileh;
use crate::direction_func::{axis_to_diag_dir, is_valid_axis, other_axis};
use crate::direction_func::{diag_dir_to_axis, is_valid_diag_direction, reverse_diag_dir};
use crate::direction_type::Direction;
use crate::direction_type::{Axis, DiagDirection, DiagDirections};
use crate::economy_type::Price;
use crate::economy_type::ROAD_STOP_TRACKBIT_FACTOR;
use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::industry::Industry;
use crate::math::clamp_u;
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_airport::AirportSpec;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID};
use crate::newgrf_debug::delete_newgrf_inspect_window;
use crate::newgrf_roadstop::{RoadStopClass, RoadStopClassID};
use crate::newgrf_station::{StationClass, StationClassID};
use crate::order_type::OrderType;
use crate::rail_type::RailType;
use crate::road::{road_type_is_road, road_type_is_tram};
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadTramType, RoadType};
use crate::script_object::PackCommand;
use crate::slope_type::Slope;
use crate::station_type::AirportAnimationTrigger;
use crate::station_type::StationAnimationTrigger;
use crate::station_type::StationFacilities;
use crate::station_type::{StationID, StationType};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_ADJOINS_MORE_THAN_ONE_EXISTING, STR_ERROR_AIRCRAFT_IN_THE_WAY,
    STR_ERROR_BRIDGE_TOO_LOW_FOR_BUOY, STR_ERROR_BRIDGE_TOO_LOW_FOR_DOCK,
    STR_ERROR_BRIDGE_TOO_LOW_FOR_RAIL_WAYPOINT, STR_ERROR_BRIDGE_TOO_LOW_FOR_ROAD_WAYPOINT,
    STR_ERROR_BRIDGE_TOO_LOW_FOR_ROADSTOP, STR_ERROR_BRIDGE_TOO_LOW_FOR_STATION,
    STR_ERROR_BUILDING_MUST_BE_DEMOLISHED, STR_ERROR_BUOY_IN_THE_WAY,
    STR_ERROR_DRIVE_THROUGH_CORNER, STR_ERROR_DRIVE_THROUGH_DIRECTION,
    STR_ERROR_DRIVE_THROUGH_JUNCTION, STR_ERROR_DRIVE_THROUGH_ON_TOWN_ROAD,
    STR_ERROR_FLAT_LAND_REQUIRED, STR_ERROR_GENERIC_OBJECT_IN_THE_WAY,
    STR_ERROR_LOCAL_AUTHORITY_REFUSES_AIRPORT, STR_ERROR_LOCAL_AUTHORITY_REFUSES_NOISE,
    STR_ERROR_MUST_DEMOLISH_AIRPORT_FIRST, STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
    STR_ERROR_MUST_DEMOLISH_BUS_STATION_FIRST, STR_ERROR_MUST_DEMOLISH_CARGO_TRAM_STATION_FIRST,
    STR_ERROR_MUST_DEMOLISH_DOCK_FIRST, STR_ERROR_MUST_DEMOLISH_PASSENGER_TRAM_STATION_FIRST,
    STR_ERROR_MUST_DEMOLISH_RAILROAD, STR_ERROR_MUST_DEMOLISH_TRUCK_STATION_FIRST,
    STR_ERROR_MUST_REMOVE_RAILWAY_STATION_FIRST, STR_ERROR_MUST_REMOVE_ROAD_STOP_FIRST,
    STR_ERROR_MUST_REMOVE_SIGNALS_FIRST, STR_ERROR_NAME_MUST_BE_UNIQUE, STR_ERROR_NO_SUITABLE_ROAD,
    STR_ERROR_SITE_UNSUITABLE, STR_ERROR_STATION_DISALLOWED_LENGTH,
    STR_ERROR_STATION_DISALLOWED_NUMBER_TRACKS, STR_ERROR_STATION_TOO_SPREAD_OUT,
    STR_ERROR_THERE_IS_NO_ROAD, STR_ERROR_THERE_IS_NO_STATION,
    STR_ERROR_TOO_CLOSE_TO_ANOTHER_AIRPORT, STR_ERROR_TOO_MANY_BUS_STOPS,
    STR_ERROR_TOO_MANY_STATION_SPECS, STR_ERROR_TOO_MANY_STATIONS_LOADING,
    STR_ERROR_TOO_MANY_TRUCK_STOPS, STR_INDUSTRY_NAME_OIL_RIG, STR_NULL,
};
use crate::tile_type::{TileIndex, TileType};
use crate::tilearea::TileArea;
use crate::town::TownCouncilAttitudes;
use crate::track_func::reverse_trackdir;
use crate::track_type::{Track, TrackBits};
use crate::vehicle_type::VehicleType;
use crate::viewport_func::TILE_HEIGHT_STEP;
use crate::water_map::{LockPart, WaterClass};
use crate::widgets::station_widget::StationViewWidgets;
use crate::window_func::{close_window_by_id, invalidate_window_data, set_window_widget_dirty};
use crate::window_type::{WindowClass, WindowNumber};
pub(crate) mod waypoint;
use crate::bridge_type::BridgeableTileInfo;
use crate::map_func::Map;
use crate::newgrf_callbacks::StationCallbackMask;
use crate::newgrf_roadstop::RoadStopAvailabilityType;
use crate::newgrf_roadstop::RoadStopSpec;
use crate::newgrf_station::StationSpec;
use crate::newgrf_station::{TileFlag, TileFlags};
use crate::rail_cmd::RailCommandServices;
use crate::raw_field::read_field;
use crate::road_stop::{
    RoadStopServices, clear_drive_through, get_by_tile as road_stop_by_tile, make_drive_through,
    next as next_road_stop, set_next as set_next_road_stop, xy as road_stop_xy,
};
use crate::roadstop_base::{ROADSTOP_POOL, RoadStop};
use crate::services::{CommandCost, CommandCostServices, CommandServices, Cost, Services};
use crate::services_assert::{native_assert, native_check};
use crate::slope_func::{get_inclined_slope_direction, get_slope_max_z, is_steep_slope};
use crate::station::BaseStation;
use crate::station_map::{GFX_DOCK_BASE_WATER_PART, GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET, StationGfx};
use crate::station_service::World;
use crate::station_type::{RoadStopType, StationFacility};
use crate::town::AuthorityServices;

/// Native station naming classes local to `station_cmd.cpp`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StationNaming(u8);
impl StationNaming {
    pub(crate) const STATIONNAMING_RAIL: Self = Self(0);
    pub(crate) const STATIONNAMING_ROAD: Self = Self(1);
    pub(crate) const STATIONNAMING_AIRPORT: Self = Self(2);
    pub(crate) const STATIONNAMING_OILRIG: Self = Self(3);
    pub(crate) const STATIONNAMING_DOCK: Self = Self(4);
    pub(crate) const STATIONNAMING_HELIPORT: Self = Self(5);
}

impl CommandServicesTable {
    /// `Station::From(st)->airport`: the airport tile area of a live station, read at this
    /// observation point.
    pub(crate) fn airport(&self, st: *mut BaseStation) -> TileArea {
        // SAFETY: The binding addresses the live station's airport area.
        unsafe { self.airport_area_of(st).read() }
    }
    /// `&Station::From(st)->airport`, in place.
    pub(crate) fn airport_area_of(&self, st: *mut BaseStation) -> *mut TileArea {
        // SAFETY: The command table names the static station services.
        (self.airport_area)((unsafe { &*self.station }.as_station)(st))
    }
    /// `BaseStation::index`, through the station table's link-graph binding.
    pub(crate) fn index(&self, st: *const BaseStation) -> StationID {
        // SAFETY: The command table names the static station services.
        crate::base_station_base::index(unsafe { &*self.station }.graphs, st)
    }
    /// `BaseStation::facilities`, through the station table's binding.
    pub(crate) fn facilities(&self, st: *const BaseStation) -> StationFacilities {
        // SAFETY: The command table names the static station services.
        StationFacilities::from_base((unsafe { &*self.station }.facilities)(st.cast_mut()))
    }
    /// `BaseStation::GetTileArea(StationType::Rail)`: a station's
    /// `train_station`, or a waypoint's rail area.
    pub(crate) fn train_station(&self, st: *const BaseStation) -> TileArea {
        let station = unsafe { &*self.station };
        let station_type = if (station.is_station)(st.cast_mut()) {
            StationType::Rail
        } else {
            StationType::RailWaypoint
        };
        (self.tile_area)(st, station_type.to_underlying())
    }
}
/// `RailStationTileLayout::RailStationTileLayout`'s layout: the custom layout `spec` defines for
/// `platforms` by `length`, or an empty span for a null spec or a size it defines none for. The
/// span views the spec's vector, which does not change between GRF loads.
pub(crate) fn rail_station_tile_layout(
    spec: *const StationSpec,
    platforms: u8,
    length: u8,
) -> crate::services::ByteSpan {
    if spec.is_null() {
        return crate::services::ByteSpan::EMPTY;
    }
    /* Look for a predefined layout for the required size. */
    let key = crate::newgrf_station::get_station_layout_key(platforms, length);
    // SAFETY: The module's contract: a non-null spec is live; the borrow ends at the return.
    unsafe { (*spec).find_layout(key) }.map_or(
        crate::services::ByteSpan::EMPTY,
        crate::services::ByteSpan::of,
    )
}

/// `statspec->tileflags.size()` of a live spec.
fn tile_flag_count(statspec: *const StationSpec) -> usize {
    // SAFETY: The module's contract: the spec is live; the borrow ends at the return.
    unsafe { (*statspec).tileflags.len() }
}

/// `GetStationBridgeableTileInfo`'s constant span of a station type without a custom spec.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BridgeSpan {
    pub data: *const BridgeableTileInfo,
    pub size: usize,
}
impl BridgeSpan {
    /// The span's entries, which are constant tables of `table/station_land.h`.
    #[expect(unsafe_code, reason = "views the process-lifetime constant table")]
    fn as_slice(self) -> &'static [BridgeableTileInfo] {
        if self.size == 0 {
            return &[];
        }
        // SAFETY: `default_bridge_info` returns a span of a process-lifetime constant table.
        unsafe { std::slice::from_raw_parts(self.data, self.size) }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SpecIndex {
    pub value: u8,
    pub valid: bool,
}
#[repr(C)]
pub struct TileIterator {
    _private: [u8; 0],
}
/// One tile of `AirportTileTableIterator`: the tile, and its `StationGfx`.
pub struct AirportTile {
    pub tile: TileIndex,
    pub gfx: crate::station_map::StationGfx,
}
#[repr(C)]
pub struct CommandServicesTable {
    pub shared: *const Services,
    pub station: *const World,
    pub rail: *const RailCommandServices,
    pub cost: *const CommandCostServices,
    pub command: *const CommandServices,
    pub authority: *const AuthorityServices,
    pub spread: extern "C" fn() -> u8,
    pub default_bridge_info: extern "C" fn(u8) -> BridgeSpan,
    pub tile_area: extern "C" fn(*const BaseStation, u8) -> TileArea,
    pub rail_spec: extern "C" fn(u32) -> *const StationSpec,
    pub links: *const crate::station_service::Links,
    pub base_move_sign: extern "C" fn(*mut BaseStation, u32),
    pub waypoint_move_sign: extern "C" fn(*mut BaseStation, u32),
    pub virtual_coord: extern "C" fn(*mut BaseStation),
    pub catchment_dirty: extern "C" fn(),
    pub facility_widget: extern "C" fn(*mut BaseStation, u8),
    pub station_available: extern "C" fn() -> bool,
    pub new_station: extern "C" fn(u32) -> *mut BaseStation,
    pub set_town: extern "C" fn(*mut BaseStation, *const crate::town_type::TownHandle),
    pub lifecycle: *const crate::station_lifecycle::Services,
    pub have_rating: extern "C" fn(*mut BaseStation, u8),
    pub road_waypoint: extern "C" fn(*mut BaseStation) -> bool,
    pub name_equals: extern "C" fn(*mut BaseStation, *const u8, usize) -> bool,
    pub set_name: extern "C" fn(*mut BaseStation, *const u8, usize),
    pub flip_airport_closed: extern "C" fn(*mut BaseStation),
    pub distant_join: extern "C" fn() -> bool,
    pub rail_association: *const crate::station_association::Services,
    pub set_train_area: extern "C" fn(*mut BaseStation, TileArea),
    pub last_train:
        unsafe extern "C" fn(*mut crate::services::Train) -> *mut crate::services::Train,
    pub train: *const crate::train::Leaves,
    pub custom_rail_index: extern "C" fn(u32) -> u32,
    pub make_rail_station: extern "C" fn(u32, u8, u16, u8, u8, u8),
    pub close_station_inspect: extern "C" fn(u32),
    pub set_custom_rail_index: extern "C" fn(u32, u8),
    pub set_random_bits: extern "C" fn(u32, u8),

    pub set_tile_flags: extern "C" fn(u32, bool, bool, bool),
    pub reset_facilities: extern "C" fn(*mut BaseStation, u8),
    pub orders_dirty: extern "C" fn(),
    pub vehicle: *const crate::vehicle::VehicleServices,
    pub stop_on_town_road: extern "C" fn() -> bool,
    pub stop_on_competitor_road: extern "C" fn() -> bool,
    pub set_stop_head: extern "C" fn(*mut BaseStation, bool, *mut RoadStop),
    /// `truck_station` or `bus_station`, in place.
    pub stop_area: extern "C" fn(*mut BaseStation, bool) -> *mut TileArea,
    pub clear_stop_area: extern "C" fn(*mut BaseStation, bool),
    pub make_drive_stop: extern "C" fn(u32, u8, u8, u8, u16, u8, u8, u8, u8),
    pub make_bay_stop: extern "C" fn(u32, u8, u16, u8, u8, u8, u8),
    pub set_custom_road_index: extern "C" fn(u32, u8),
    pub custom_road_index: extern "C" fn(u32) -> u32,

    pub remove_stop_tile_data: extern "C" fn(*mut BaseStation, u32),
    pub close_stop_inspect: extern "C" fn(u32),
    pub set_road_waypoint_area: extern "C" fn(*mut BaseStation, TileArea),
    pub road_vehicle_owner: extern "C" fn(crate::vehicle::VehicleRef) -> *mut crate::road::State,
    pub order_station_location: extern "C" fn(crate::vehicle::VehicleRef, u16) -> u32,
    pub aircraft: *const crate::aircraft::Leaves,
    pub airport_runtime: *const crate::newgrf_airport::Services,
    pub iterator_tile: extern "C" fn(*mut TileIterator) -> u32,
    pub iterator_next: extern "C" fn(*mut TileIterator),
    pub town_max_noise: extern "C" fn(*const crate::town_type::TownHandle) -> u16,
    pub station_town: extern "C" fn(*mut BaseStation) -> *const crate::town_type::TownHandle,
    pub airport_tile: extern "C" fn(*const BaseStation) -> u32,
    pub airport_type: extern "C" fn(*const BaseStation) -> u8,
    /// `Station::airport.rotation`.
    pub airport_rotation: extern "C" fn(*const BaseStation) -> u8,
    pub airport_airplanes: extern "C" fn(*const std::ffi::c_void) -> bool,
    pub set_airport_details: extern "C" fn(*mut BaseStation, u8, u8, u8),
    pub make_airport: extern "C" fn(u32, u8, u16, u8, u8),
    /// `&st->airport` of a station, in place.
    pub airport_area: extern "C" fn(*mut crate::station::Station) -> *mut TileArea,

    pub station_view_invalidate: extern "C" fn(*mut BaseStation, i32),
    pub town_view_dirty: extern "C" fn(*const crate::town_type::TownHandle),
    pub aircraft_vehicle: extern "C" fn(crate::vehicle::VehicleRef) -> crate::aircraft::Vehicle,
    pub delete_airport_storage: extern "C" fn(*mut BaseStation),
    pub clear_airport: extern "C" fn(*mut BaseStation),
    pub clear: *const crate::ground::ClearServices,
    pub restoration: *const crate::water::RestorationServices,
    pub set_ship_area: extern "C" fn(*mut BaseStation, TileArea),
    /// `ship_station`, in place.
    pub ship_station_area: extern "C" fn(*mut BaseStation) -> *mut TileArea,
    pub docking_clear: extern "C" fn(*mut BaseStation),
    /// `docking_station`, in place.
    pub docking_area: extern "C" fn(*mut BaseStation) -> *mut TileArea,
    pub make_dock: extern "C" fn(u32, u8, u16, u8, u8),
    pub make_oilrig: extern "C" fn(u32, u16, u8),
    pub set_station_owner: extern "C" fn(*mut BaseStation, u8),
    pub set_airport_kind_rotation: extern "C" fn(*mut BaseStation, u8, u8),
    /// `Station::industry = industry`.
    pub set_associated_industry: extern "C" fn(*mut BaseStation, *mut Industry),
    pub set_facilities: extern "C" fn(*mut BaseStation, u8),
    pub set_build_date: extern "C" fn(*mut BaseStation, i32),
    pub associated_industry: extern "C" fn(*mut BaseStation) -> *mut Industry,
    pub autoslope_axis: extern "C" fn(u32, i32, u8, u8) -> bool,
    pub station_list_classes_invalidate: extern "C" fn(),
    // Waypoint command leaves; canonical shells and shared map services.
    pub clear_cached_name: extern "C" fn(*mut BaseStation),
    pub clear_name: extern "C" fn(*mut BaseStation),
    pub make_buoy: extern "C" fn(u32, u16, crate::water_map::WaterClass),
    pub make_rail_waypoint: extern "C" fn(u32, u8, u16, u8, u8, crate::rail_type::RailType),
    pub new_waypoint: extern "C" fn(u32) -> *mut BaseStation,
    /// `road_waypoint_area`, in place.
    pub road_waypoint_tile_area: extern "C" fn(*mut BaseStation) -> *mut TileArea,
    pub set_facility_bits: extern "C" fn(*mut BaseStation, u8),
    pub set_location: extern "C" fn(*mut BaseStation, u32),
    pub set_road_waypoint: extern "C" fn(*mut BaseStation),
    pub set_string_id: extern "C" fn(*mut BaseStation, u32),
    pub string_id: extern "C" fn(*mut BaseStation) -> u32,
    pub waypoint_available: extern "C" fn() -> bool,
    pub waypoint_default_name: extern "C" fn(*mut BaseStation),
    pub waypoint_view_invalidate: extern "C" fn(*mut BaseStation),
}
// Call-local helper contexts contain the original inputs and live native result
// slots. Mutable terrain/station scratch is reborrowed for one helper invocation;
// no world-state borrow is retained across a command or callback.
/// `IsStationBridgeAboveOk`'s arguments.
#[derive(Clone, Copy)]
struct StationBridgeCheck<'a> {
    out: Cost<'a>,
    /// Tile to test.
    tile: TileIndex,
    /// Bridgeable info of the station or road stop spec, or of its type's default.
    bridgeable_info: &'a [BridgeableTileInfo],
    /// Type of station.
    station_type: StationType,
    /// Layout piece of road station to test.
    layout: StationGfx,
    /// Height of bridge to test.
    bridge_height: i32,
    /// Error message if bridge is disallowed.
    disallowed_msg: StringID,
}

/// `FindJoiningBaseStation`'s arguments.
#[derive(Clone, Copy)]
struct JoiningStation<'a> {
    out: Cost<'a>,
    /// An existing station we build over.
    existing_station: StationID,
    /// The station to join to.
    station_to_join: StationID,
    /// Whether adjacent stations are allowed.
    adjacent: bool,
    /// The area of the newly build station.
    ta: TileArea,
    /// Whether to find a waypoint (`FindJoiningWaypoint`) rather than a station.
    waypoint: bool,
    /// Whether to find a road waypoint.
    road: bool,
    /// The error message when building a station on top of others.
    error_message: StringID,
}

/// `CheckFlatLandRailStation`'s arguments.
struct RailStationLandCheck<'a> {
    cost: Cost<'a>,
    ret: Cost<'a>,
    /// Tile to check.
    tile_cur: TileIndex,
    /// North tile of the area being checked.
    north_tile: TileIndex,
    /// Height allowed for the tile; set to this tile's height if negative.
    allowed_z: &'a mut i32,
    flags: DoCommandFlags,
    /// Rail station axis.
    axis: Axis,
    /// `StationID` to be queried and returned if available.
    station: &'a mut StationID,
    /// The rail type to check for (overbuilding rail stations over rail).
    rt: RailType,
    /// List of trains with PBS reservations on the tiles.
    affected_vehicles: &'a mut Vec<*mut crate::services::Train>,
    /// Station class.
    spec_class: StationClassID,
    /// Index into the station class.
    spec_index: u16,
    /// Platform length.
    plat_len: u8,
    /// Number of platforms.
    numtracks: u8,
}

/// `CheckFlatLandRailStation`'s inputs for overbuilding a plain rail tile.
struct RailOverbuild<'a> {
    cost: Cost<'a>,
    ret: Cost<'a>,
    tile_cur: TileIndex,
    rt: RailType,
    invalid_dirs: DiagDirections,
    flags: DoCommandFlags,
    affected_vehicles: &'a mut Vec<*mut crate::services::Train>,
}

/// `CalculateRailStationCost`'s arguments.
struct RailStationCost<'a> {
    cost: Cost<'a>,
    ret: Cost<'a>,
    /// Area to check.
    tile_area: TileArea,
    flags: DoCommandFlags,
    /// Rail station axis.
    axis: Axis,
    /// `StationID` to be queried and returned if available.
    station: &'a mut StationID,
    /// The rail type to check for (overbuilding rail stations over rail).
    rt: RailType,
    /// List of trains with PBS reservations on the tiles.
    affected_vehicles: &'a mut Vec<*mut crate::services::Train>,
    /// Station class.
    spec_class: StationClassID,
    /// Index into the station class.
    spec_index: u16,
    /// Platform length.
    plat_len: u8,
    /// Number of platforms.
    numtracks: u8,
}

/// `CheckFlatLandRoadStop`'s arguments.
struct RoadStopLandCheck<'a> {
    cost: Cost<'a>,
    ret: Cost<'a>,
    /// Tile to check.
    cur_tile: TileIndex,
    /// Height allowed for the tile; set to this tile's height if negative.
    allowed_z: &'a mut i32,
    /// Spec of road stop to be built.
    spec: *const RoadStopSpec,
    flags: DoCommandFlags,
    /// Prohibited directions.
    invalid_dirs: DiagDirections,
    /// True if trying to build a drive-through station.
    is_drive_through: bool,
    /// Station type (bus, truck or road waypoint).
    station_type: StationType,
    /// Axis of a drive-through road stop.
    axis: Axis,
    /// `StationID` to be queried and returned if available.
    station: &'a mut StationID,
    /// Road type to build, may be `INVALID_ROADTYPE` if an existing road is required.
    rt: RoadType,
}

/// `CalculateRoadStopCost`'s arguments.
struct RoadStopCost<'a> {
    cost: Cost<'a>,
    ret: Cost<'a>,
    /// Area to check.
    tile_area: TileArea,
    flags: DoCommandFlags,
    /// True if trying to build a drive-through station.
    is_drive_through: bool,
    /// Station type (bus, truck or road waypoint).
    station_type: StationType,
    /// Spec of road stop being built.
    roadstopspec: *const RoadStopSpec,
    /// Axis of a drive-through road stop.
    axis: Axis,
    /// Entrance direction for normal stops.
    ddir: DiagDirection,
    /// `StationID` to be queried and returned if available.
    est: &'a mut StationID,
    /// Road type to build, may be `INVALID_ROADTYPE` if an existing road is required.
    rt: RoadType,
    /// The cost to build one road stop of the current type.
    unit_cost: i64,
}

/// `RemoveFromRailBaseStation`'s arguments.
#[derive(Clone, Copy)]
struct RailStationRemoval<'a> {
    total_cost: Cost<'a>,
    ret: Cost<'a>,
    error: Cost<'a>,
    /// The area to clear station tile from.
    ta: TileArea,
    flags: DoCommandFlags,
    /// The cost for removing the tile, including the rail.
    removal_cost: i64,
    /// Whether to keep the rail of the station.
    keep_rail: bool,
    /// Whether to remove from waypoints rather than stations.
    waypoint: bool,
}

/// `RemoveGenericRoadStop`'s arguments.
#[derive(Clone, Copy)]
struct RoadStopRemoval<'a> {
    cost: Cost<'a>,
    ret: Cost<'a>,
    last_error: Cost<'a>,
    flags: DoCommandFlags,
    /// Tile area of road stop or road waypoint tiles to remove.
    roadstop_area: TileArea,
    /// Whether to remove road waypoints or road stops.
    road_waypoint: bool,
    /// Remove roads of drive-through stops?
    remove_road: bool,
}

/// `ChangeTileOwner_Station`'s arguments.
#[derive(Clone, Copy)]
struct StationOwnerChange<'a> {
    ownership: &'a crate::tile_owner::Context,
    cost: Cost<'a>,
    ret: Cost<'a>,
    error: Cost<'a>,
    tile: TileIndex,
    old_owner: CompanyID,
    new_owner: CompanyID,
}

/// `GetBridgeTooLowMessageForStationType`: get the error message for a bridge that is
/// too low for a station type.
fn get_bridge_too_low_message_for_station_type(station_type: StationType) -> StringID {
    const TOO_LOW_MSGS: [StringID; StationType::End.to_underlying() as usize] = [
        STR_ERROR_BRIDGE_TOO_LOW_FOR_STATION,       // Rail
        StringID::INVALID_STRING_ID,                // Airport
        STR_ERROR_BRIDGE_TOO_LOW_FOR_ROADSTOP,      // Truck
        STR_ERROR_BRIDGE_TOO_LOW_FOR_ROADSTOP,      // Bus
        StringID::INVALID_STRING_ID,                // Oilrig
        STR_ERROR_BRIDGE_TOO_LOW_FOR_DOCK,          // Dock
        STR_ERROR_BRIDGE_TOO_LOW_FOR_BUOY,          // Buoy
        STR_ERROR_BRIDGE_TOO_LOW_FOR_RAIL_WAYPOINT, // RailWaypoint
        STR_ERROR_BRIDGE_TOO_LOW_FOR_ROAD_WAYPOINT, // RoadWaypoint
    ];
    TOO_LOW_MSGS[usize::from(station_type.to_underlying())]
}

struct Ctx<'a> {
    s: &'a CommandServicesTable,
    shared: &'a Services,
    cost: &'a CommandCostServices,
    command: &'a CommandServices,
    map: std::cell::Cell<Option<Map>>,
}
impl<'a> Ctx<'a> {
    unsafe fn new(s: *const CommandServicesTable) -> Self {
        // SAFETY: immutable native tables outlive every synchronous entry.
        let s = unsafe { &*s };
        let shared = unsafe { &*s.shared };
        Self {
            s,
            shared,
            cost: unsafe { &*s.cost },
            command: unsafe { &*s.command },
            map: std::cell::Cell::new(None),
        }
    }
    /// The catchment tables for this entry.
    fn catchment(&self) -> crate::station::Ctx<'a> {
        crate::station::Ctx::from_shared(self.shared)
    }
    /// `st->rect`, for immediate access only.
    fn rect(&self, st: *mut BaseStation) -> *mut crate::station::StationRect {
        // SAFETY: Live station owner.
        unsafe { crate::station::rect((self.world().owner)(st)) }
    }
    /// `*out = st->rect.BeforeAddRect(area, mode)`.
    fn before_add_rect(
        &self,
        out: Cost<'_>,
        st: *mut BaseStation,
        area: TileArea,
        mode: StationRectMode,
    ) {
        let c = self.catchment();
        // SAFETY: The live Rust-owned rectangle, updated in place as the original
        // does. Its callbacks (the spread setting, map reads and the native
        // assertion) never access a station rectangle.
        let ok = unsafe { &mut *self.rect(st) }.before_add_rect(
            area.tile,
            i32::from(area.w),
            i32::from(area.h),
            mode,
            &c,
        );
        if ok {
            out.zero();
        } else {
            out.error(STR_ERROR_STATION_TOO_SPREAD_OUT);
        }
    }
    /// `*out = st->rect.BeforeAddTile(tile, mode)`.
    fn before_add_tile(
        &self,
        out: Cost<'_>,
        st: *mut BaseStation,
        tile: TileIndex,
        mode: StationRectMode,
    ) {
        let c = self.catchment();
        // SAFETY: As in `before_add_rect`.
        let ok = unsafe { &mut *self.rect(st) }.before_add_tile(tile, mode, &c);
        if ok {
            out.zero();
        } else {
            out.error(STR_ERROR_STATION_TOO_SPREAD_OUT);
        }
    }
    /// `st->rect.AfterRemoveTile(st, tile)`.
    fn after_remove_tile(&self, st: *mut BaseStation, tile: TileIndex) {
        let c = self.catchment();
        let id = (c.c.id)(st);
        // SAFETY: As in `before_add_rect`; the map scans read only tile types and
        // station indices.
        unsafe { &mut *self.rect(st) }.after_remove_tile(id, tile, &c);
    }
    /// `st->rect.AfterRemoveRect(st, area)`.
    fn after_remove_rect(&self, st: *mut BaseStation, area: TileArea) {
        let c = self.catchment();
        let id = (c.c.id)(st);
        // SAFETY: As in `after_remove_tile`.
        unsafe { &mut *self.rect(st) }.after_remove_rect(id, area, &c);
    }
    /// `st->rect.PtInExtendedRect(TileX(tile), TileY(tile))`.
    #[allow(clippy::cast_possible_wrap)]
    fn rect_contains(&self, st: *mut BaseStation, tile: TileIndex) -> bool {
        let map = self.map();
        let (x, y) = (map.tile_x(tile) as i32, map.tile_y(tile) as i32);
        // SAFETY: Live owner; the test reads its fields in place without a callback.
        unsafe { &*self.rect(st) }.pt_in_extended_rect(x, y, 0)
    }
    /// `Station::From(st)->RecomputeCatchment(no_clear)`.
    fn recompute_catchment(&self, st: *mut BaseStation, no_clear_nearby_lists: bool) {
        crate::station::recompute_catchment(st, no_clear_nearby_lists, &self.catchment());
    }
    /// Read a station area at this observation point.
    fn area(area: *mut TileArea) -> TileArea {
        // SAFETY: The accessor addresses a live station area.
        unsafe { area.read() }
    }
    /// `TileArea::Add` on a station area resolved in place for this call.
    fn area_add(&self, area: *mut TileArea, tile: TileIndex) {
        // SAFETY: The accessor addresses a live station area; nothing else borrows it.
        unsafe { (*area).add(tile, self.map()) };
    }
    fn map(&self) -> Map {
        if let Some(map) = self.map.get() {
            return map;
        }
        let map = self.shared.map();
        self.map.set(Some(map));
        map
    }
    fn c(&self, cost: *mut CommandCost) -> Cost<'a> {
        Cost(cost, self.cost)
    }
    /// `CheckBuildableTile`: checks if the given tile is buildable, flat and has
    /// a certain height. If `allowed_z` is negative, it will be set to the
    /// height of this tile.
    fn check_buildable(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        invalid_dirs: DiagDirections,
        allowed_z: &mut i32,
        allow_steep: bool,
        check_bridge: bool,
    ) {
        if check_bridge && crate::map_func::World::new(self.shared).is_bridge_above(tile) {
            return out.error(STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST);
        }
        // The native output is a live command slot for this entry.
        self.command.no_vehicle(out.0, tile);
        if out.failed() {
            return;
        }
        let world = crate::map_func::World::new(self.shared);
        let (tileh, z) = world.tile_slope_z(tile);
        /* Prohibit building if
         *   1) The tile is "steep" (i.e. stretches two height levels).
         *   2) The tile is non-flat and the build_on_slopes switch is disabled.
         */
        if (!allow_steep && is_steep_slope(tileh))
            || (!self.shared.settings().build_on_slopes() && tileh != Slope::SLOPE_FLAT)
        {
            return out.error(STR_ERROR_FLAT_LAND_REQUIRED);
        }
        out.set(0);
        let flat_z = z + get_slope_max_z(tileh);
        if tileh != Slope::SLOPE_FLAT {
            /* Forbid building if the tile faces a slope in a invalid direction. */
            for dir in
                DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END)
            {
                if invalid_dirs.test(dir) && !can_build_depot_by_tileh(dir, tileh) {
                    return out.error(STR_ERROR_FLAT_LAND_REQUIRED);
                }
            }
            out.add_cost(crate::company::price(Price::PR_BUILD_FOUNDATION));
        }
        /* The level of this tile must be equal to allowed_z. */
        if *allowed_z < 0 {
            /* First tile. */
            *allowed_z = flat_z;
        } else if *allowed_z != flat_z {
            out.error(STR_ERROR_FLAT_LAND_REQUIRED);
        }
    }
    /// `IsStationBridgeAboveOk`: test if a bridge can be built above a station.
    fn is_station_bridge_above_ok(&self, context: StationBridgeCheck<'_>) {
        let StationBridgeCheck {
            out,
            tile,
            bridgeable_info,
            station_type,
            layout,
            bridge_height,
            disallowed_msg,
        } = context;
        let height = bridgeable_info
            .get(usize::from(layout.base()))
            .map_or(0, |info| info.height);
        if height == 0 {
            if disallowed_msg != StringID::INVALID_STRING_ID {
                return out.error(disallowed_msg);
            }
            /* Get normal error message associated with clearing the tile. */
            crate::landscape_cmd::clear_command(
                self.command,
                out.0,
                tile,
                DoCommandFlags::from_element(DoCommandFlag::Auto),
            );
            return;
        }
        let world = crate::map_func::World::new(self.shared);
        if world.tile_max_z(tile) + i32::from(height) > bridge_height {
            let height_diff =
                (world.tile_max_z(tile) + i32::from(height) - bridge_height) * TILE_HEIGHT_STEP;
            (self.cost.error_param)(
                out.0,
                get_bridge_too_low_message_for_station_type(station_type).base(),
                height_diff as u64,
            );
            return;
        }
        out.zero();
    }
    /// The shared body of `IsRailStationBridgeAboveOk`, `IsRoadStationBridgeAboveOk`,
    /// `IsDockBridgeAboveOk` and `IsBuoyBridgeAboveOk` without a custom spec: test
    /// if a station part can be built below a bridge.
    fn default_bridge_above_ok(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        station_type: StationType,
        layout: StationGfx,
    ) {
        let world = crate::map_func::World::new(self.shared);
        if !world.is_bridge_above(tile) {
            return out.zero();
        }
        let rampsouth = world.get_southern_bridge_end(tile);
        self.is_station_bridge_above_ok(StationBridgeCheck {
            out,
            tile,
            bridgeable_info: (self.s.default_bridge_info)(station_type.to_underlying()).as_slice(),
            station_type,
            layout,
            bridge_height: world.get_bridge_height(rampsouth),
            disallowed_msg: STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
        });
    }
}

/// `CheckBuildableTile`: checks if the given tile is buildable, flat and has a certain height,
/// writing the cost or error to `out`. If `allowed_z` is negative, it is set to the height of
/// this tile.
/// # Safety
/// Tables and native output are live for this call.
pub(crate) unsafe fn check_buildable_tile(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    tile: TileIndex,
    invalid_dirs: DiagDirections,
    allowed_z: &mut i32,
    allow_steep: bool,
    check_bridge: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.check_buildable(
        c.c(out),
        tile,
        invalid_dirs,
        allowed_z,
        allow_steep,
        check_bridge,
    );
}

/// `GetAirportNoiseLevelForDistance`.
/// # Safety
/// The immutable native table, authority table and airport spec are live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_noise(
    s: *const CommandServicesTable,
    spec: *const AirportSpec,
    distance: u32,
) -> u8 {
    unsafe { Ctx::new(s) }.get_airport_noise_level_for_distance(spec, distance)
}

/// `CheckBuildAbove_Station` into `out`: check bridge construction above the existing
/// station's actual spec.
/// # Safety
/// Immutable native tables and output slot are live for this call.
pub(crate) unsafe fn check_build_above_station(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    tile: TileIndex,
    height: i32,
) {
    crate::witness::hit(crate::witness::STATION_CMD_BUILD_ABOVE);
    let c = unsafe { Ctx::new(s) };
    c.check_build_above_station(c.c(out), tile, height);
}
/// Check bridge construction above the existing station's actual spec.
/// # Safety
/// Immutable native tables and output slot are live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_build_above(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    tile: u32,
    height: i32,
) {
    unsafe { check_build_above_station(s, out, TileIndex::from_base(tile), height) };
}

impl Ctx<'_> {
    fn world(&self) -> &World {
        unsafe { &*self.s.station }
    }
    fn links(&self) -> &crate::station_service::Links {
        unsafe { &*self.s.links }
    }
    /// `Station::GetIfValid`.
    fn full_station(&self, id: StationID) -> *mut BaseStation {
        let st = (self.world().get)(id.base());
        if st.is_null() || !(self.world().is_station)(st) {
            std::ptr::null_mut()
        } else {
            st
        }
    }
    /// `Waypoint::GetIfValid`.
    fn waypoint(&self, id: StationID) -> *mut BaseStation {
        let st = (self.world().get)(id.base());
        if st.is_null() || (self.world().is_station)(st) {
            std::ptr::null_mut()
        } else {
            st
        }
    }
    /// `UpdateStationSignCoord`.
    fn update_station_sign_coord(&self, st: *mut BaseStation) {
        let owner = (self.world().owner)(st);
        // SAFETY: Live owner; immediate reads.
        if unsafe { crate::station::rect_is_empty(owner) } {
            return; // no tiles belong to this station
        }
        let r = unsafe { crate::station::rect(owner) };
        /* clamp sign coord to be inside the station rect */
        let xy = base_station_base::xy(st);
        // SAFETY: Field-sized reads of the live rectangle at the clamp; no callback
        // runs between them.
        let new_xy = self.map().tile_xy(
            clamp_u(
                self.map().tile_x(xy),
                unsafe { (*r).left } as u32,
                unsafe { (*r).right } as u32,
            ),
            clamp_u(
                self.map().tile_y(xy),
                unsafe { (*r).top } as u32,
                unsafe { (*r).bottom } as u32,
            ),
        );
        crate::station::spatial::station_move_sign(self.shared, st, new_xy);
        if !(self.world().is_station)(st) {
            return;
        }
        for cargo in 0..CargoType::NUM_CARGO.base() {
            let lg = crate::linkgraph::live::station_graph(
                st,
                crate::cargo_type::CargoType::from_base(cargo),
                self.links().graphs,
            );
            if lg.is_null() {
                continue;
            }
            let node = (self.links().graphs.node)(st, cargo);
            let xy = base_station_base::xy(st);
            // SAFETY: The station's live graph; no call lies inside this borrow.
            unsafe { &mut *lg }.nodes[usize::from(node)].update_location(xy);
        }
    }
    /// `DeleteStationIfEmpty`: this is called right after a station was deleted.
    /// It checks if the whole station is free of substations, and if so, the
    /// station will be deleted after a little while.
    fn delete_station_if_empty(&self, st: *mut BaseStation) {
        let owner = (self.world().owner)(st);
        if !self.world().in_use(st) {
            // SAFETY: canonical owner, serialized scalar write ends before UI reentry.
            let fields = unsafe { crate::station_service::fields(owner) };
            unsafe { (&raw mut (*fields).delete_ctr).write(0) };
            (self.world().station_list_invalidation)(st, 0);
        }
        /* station remains but it probably lost some parts - station sign should stay in the station boundaries */
        self.update_station_sign_coord(st);
    }
    /// `Station::AfterStationTileSetChange`: after adding/removing tiles to
    /// station, update some station-related stuff.
    fn after_station_tile_set_change(
        &self,
        st: *mut BaseStation,
        adding: bool,
        station_type: StationType,
    ) {
        (self.s.virtual_coord)(st);
        (self.command.infrastructure_dirty)((self.world().station_owner)(st));
        if adding {
            self.recompute_catchment(st, false);
            (self.s.catchment_dirty)();
            (self.world().station_list_invalidation)(st, 0);
        } else {
            (self.s.catchment_dirty)();
        }
        (self.s.facility_widget)(st, station_type.to_underlying());
        if adding {
            // `UpdateStationAcceptance(st, false)`, owned by `station_service.rs`.
            unsafe {
                crate::station_service::update_station_acceptance(st, false, &*self.s.station);
            };
            invalidate_window_data(
                WindowClass::WC_SELECT_STATION,
                WindowNumber::from_base(0),
                0,
                false,
            );
        } else {
            self.delete_station_if_empty(st);
            self.recompute_catchment(st, false);
        }
    }
    /// `FindJoiningBaseStation`: find a nearby station that joins this station.
    fn find_joining_base_station(&self, context: JoiningStation<'_>) -> *mut BaseStation {
        let JoiningStation {
            out,
            existing_station,
            station_to_join,
            adjacent,
            ta,
            waypoint,
            road,
            error_message,
        } = context;
        crate::witness::hit(crate::witness::STATION_CMD_JOIN);
        let mut st = std::ptr::null_mut();
        let mut check_surrounding = true;
        let get_if_valid = |id| {
            if waypoint {
                self.waypoint(id)
            } else {
                self.full_station(id)
            }
        };
        let filter = |p| !waypoint || (self.s.road_waypoint)(p) == road;
        if existing_station != StationID::Invalid {
            if adjacent && existing_station != station_to_join {
                /* You can't build an adjacent station over the top of one that
                 * already exists. */
                out.error(error_message);
                return st;
            }
            /* Extend the current station, and don't check whether it will
             * be near any other stations. */
            let candidate = get_if_valid(existing_station);
            if !candidate.is_null() && filter(candidate) {
                st = candidate;
            }
            check_surrounding = st.is_null();
        } else {
            /* There's no station here. Don't check the tiles surrounding this
             * one if the company wanted to build an adjacent station. */
            if adjacent {
                check_surrounding = false;
            }
        }
        if check_surrounding {
            /* Make sure there is no more than one other station around us that is owned by us. */
            // `GetStationAround`.
            let mut ta = ta;
            ta.expand(
                1,
                self.map(),
                crate::map_func::World::new(self.shared).size_y(),
            );
            let company = CompanyID::from_base((self.shared.current_company)());
            let mut closest_station = existing_station;
            /* check around to see if there are any stations there owned by the company */
            for tile_cur in ta.tiles(self.map()) {
                let world = crate::map_func::World::new(self.shared);
                if !world.is_tile_type(tile_cur, TileType::MP_STATION) {
                    continue;
                }
                let t = world.get_station_index(tile_cur);
                let candidate = get_if_valid(t);
                if candidate.is_null()
                    || CompanyID::from_base((self.world().station_owner)(candidate)) != company
                    || !filter(candidate)
                {
                    continue;
                }
                if closest_station == StationID::Invalid {
                    closest_station = t;
                } else if closest_station != t {
                    out.error(STR_ERROR_ADJOINS_MORE_THAN_ONE_EXISTING);
                    return std::ptr::null_mut();
                }
            }
            st = if closest_station == StationID::Invalid {
                std::ptr::null_mut()
            } else {
                get_if_valid(closest_station)
            };
        }
        /* Distant join */
        if st.is_null() && station_to_join != StationID::Invalid {
            st = get_if_valid(station_to_join);
        }
        out.zero();
        st
    }
    /// `GetClosestDeletedStation`: find the closest deleted station of the
    /// current company, or null if too far.
    fn get_closest_deleted_station(&self, tile: TileIndex) -> *mut BaseStation {
        let mut threshold = 8;
        let mut best_station: *mut BaseStation = std::ptr::null_mut();
        crate::station::spatial::for_all_stations_radius(self.shared, tile, threshold, |st| {
            if self.world().in_use(st)
                || CompanyID::from_base((self.world().station_owner)(st))
                    != CompanyID::from_base((self.shared.current_company)())
            {
                return;
            }
            let cur_dist = self
                .map()
                .distance_manhattan(tile, base_station_base::xy(st));
            if cur_dist < threshold {
                threshold = cur_dist;
                best_station = st;
            } else if cur_dist == threshold && !best_station.is_null() {
                /* In case of a tie, lowest station ID wins */
                let graphs = self.links().graphs;
                if crate::base_station_base::index(graphs, st)
                    < crate::base_station_base::index(graphs, best_station)
                {
                    best_station = st;
                }
            }
        });
        best_station
    }
    /// `BuildStationPart`: common part of building various station parts and
    /// possibly attaching them to an existing one; returns the station to attach to.
    fn build_station_part(
        &self,
        out: Cost<'_>,
        mut st: *mut BaseStation,
        flags: DoCommandFlags,
        reuse: bool,
        area: TileArea,
        name_class: StationNaming,
    ) -> *mut BaseStation {
        /* Find a deleted station close to us */
        if st.is_null() && reuse {
            st = self.get_closest_deleted_station(area.tile);
            if !st.is_null() {
                crate::witness::hit(crate::witness::STATION_CMD_REUSE);
            }
        }
        if !st.is_null() {
            if CompanyID::from_base((self.world().station_owner)(st))
                != CompanyID::from_base((self.shared.current_company)())
            {
                crate::command_func::cmd_error(out);
                return st;
            }
            self.before_add_rect(out, st, area, StationRectMode::ADD_TEST);
            if out.failed() {
                return st;
            }
        } else {
            /* allocate and initialize new station */
            if !(self.s.station_available)() {
                out.error(STR_ERROR_TOO_MANY_STATIONS_LOADING);
                return st;
            }
            if flags.test(DoCommandFlag::Execute) {
                st = (self.s.new_station)(area.tile.base());
                crate::station::spatial::insert(self.shared, st);
                let town =
                    crate::town::spatial::closest_town_from_tile(self.shared, area.tile, u32::MAX);
                (self.s.set_town)(st, town);
                (self.s.set_string_id)(
                    st,
                    crate::station_lifecycle::generate_station_name(
                        st,
                        area.tile,
                        name_class,
                        unsafe { &*self.s.lifecycle },
                    )
                    .base(),
                );
                let current = CompanyID::from_base((self.shared.current_company)());
                if crate::company_base::is_valid_id(self.shared, current) {
                    (self.s.have_rating)(st, current.base());
                }
            }
        }
        out.zero();
        st
    }
}

/// `CmdRenameStation`'s arguments.
#[derive(Clone, Copy)]
struct CmdRenameStation {
    /// Station ID that is to be renamed.
    station_id: StationID,
    /// The new name, or an empty string when resetting to the default.
    text: *const u8,
    /// The byte length of `text`.
    length: usize,
}
/// `CmdMoveStationName`'s arguments.
#[derive(Clone, Copy)]
struct CmdMoveStationName {
    /// Id of the station.
    station_id: StationID,
    /// Tile to move the station name to.
    tile: TileIndex,
}
/// `CmdOpenCloseAirport`'s arguments.
#[derive(Clone, Copy)]
struct CmdOpenCloseAirport {
    /// Station ID of the airport.
    station_id: StationID,
}

impl Ctx<'_> {
    /// `CmdRenameStation`: rename a station.
    fn cmd_rename_station(&self, out: Cost<'_>, flags: DoCommandFlags, args: CmdRenameStation) {
        crate::witness::hit(crate::witness::STATION_CMD_RENAME);
        let st = self.full_station(args.station_id);
        if st.is_null() {
            return crate::command_func::cmd_error(out);
        }
        unsafe {
            self.command.ownership(
                out.0,
                CompanyID::from_base((self.world().station_owner)(st)),
                TileIndex::from_base(0),
            );
        }
        if out.failed() {
            return;
        }
        let reset = args.length == 0;
        if !reset {
            if (self.shared.utf8_length)(args.text, args.length)
                >= crate::station_type::MAX_LENGTH_STATION_NAME_CHARS
            {
                return crate::command_func::cmd_error(out);
            }
            // `IsUniqueStationName`.
            for index in 0..(self.world().pool_size)() {
                let candidate = self.full_station(StationID::from_base(index as u16));
                if !candidate.is_null() && (self.s.name_equals)(candidate, args.text, args.length) {
                    return out.error(STR_ERROR_NAME_MUST_BE_UNIQUE);
                }
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            (self.s.clear_cached_name)(st);
            if reset {
                (self.s.clear_name)(st);
            } else {
                (self.s.set_name)(st, args.text, args.length);
            }
            (self.s.virtual_coord)(st);
            (self.world().station_list_invalidation)(st, 1);
        }
        out.zero();
    }
    /// `CmdMoveStationName`: move a station name; returns the station ID.
    fn cmd_move_station_name(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdMoveStationName,
    ) -> StationID {
        crate::witness::hit(crate::witness::STATION_CMD_MOVE_NAME);
        let tile = args.tile;
        let st = self.full_station(args.station_id);
        if st.is_null() {
            crate::command_func::cmd_error(out);
            return StationID::Invalid;
        }
        let owner = CompanyID::from_base((self.world().station_owner)(st));
        if owner != CompanyID::OWNER_NONE {
            unsafe {
                self.command
                    .ownership(out.0, owner, TileIndex::from_base(0));
            }
            if out.failed() {
                return StationID::Invalid;
            }
        }
        if !self.rect_contains(st, tile) {
            out.error(STR_ERROR_SITE_UNSUITABLE);
            return StationID::Invalid;
        }
        let mut search = SignSearch {
            station: st,
            tile,
            other: false,
        };
        /* Check if the tile is the base tile of another station */
        crate::station::spatial::for_all_stations_radius(self.shared, tile, 0, |st| {
            search.visit(st);
        });
        if search.other {
            out.error(STR_ERROR_SITE_UNSUITABLE);
            return StationID::Invalid;
        }
        if flags.test(DoCommandFlag::Execute) {
            crate::station::spatial::station_move_sign(self.shared, st, tile);
            (self.s.virtual_coord)(st);
        }
        out.zero();
        args.station_id
    }
    /// `CmdOpenCloseAirport`: open/close an airport to incoming aircraft.
    fn cmd_open_close_airport(
        &self,
        out: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdOpenCloseAirport,
    ) {
        let st = self.full_station(args.station_id);
        if st.is_null() {
            return crate::command_func::cmd_error(out);
        }
        let owner = CompanyID::from_base((self.world().station_owner)(st));
        if !StationFacilities::from_base((self.world().facilities)(st))
            .test(StationFacility::Airport)
            || owner == CompanyID::OWNER_NONE
        {
            return crate::command_func::cmd_error(out);
        }
        unsafe {
            self.command
                .ownership(out.0, owner, TileIndex::from_base(0));
        }
        if out.failed() {
            return;
        }
        if flags.test(DoCommandFlag::Execute) {
            (self.s.flip_airport_closed)(st);
            set_window_widget_dirty(
                WindowClass::WC_STATION_VIEW,
                WindowNumber::from(args.station_id),
                StationViewWidgets::WID_SV_CLOSE_AIRPORT.to_underlying(),
            );
        }
        out.zero();
    }
    /// `BaseStation::TileBelongsToRailStation` for a station or waypoint shell.
    fn tile_belongs_to_rail_station(&self, st: *mut BaseStation, tile: TileIndex) -> bool {
        crate::station_base::tile_belongs_to_rail_station(
            self.shared,
            !(self.world().is_station)(st),
            crate::base_station_base::index(self.links().graphs, st),
            tile,
        )
    }
    /// `TileBelongsToShipStation`.
    fn tile_belongs_to_ship_station(&self, st: *mut BaseStation, tile: TileIndex) -> bool {
        let world = crate::map_func::World::new(self.shared);
        world.is_dock_tile(tile)
            && world.get_station_index(tile)
                == crate::base_station_base::index(self.links().graphs, st)
    }
    /// `TileBelongsToRoadWaypointStation`.
    fn tile_belongs_to_road_waypoint_station(&self, st: *mut BaseStation, tile: TileIndex) -> bool {
        let world = crate::map_func::World::new(self.shared);
        world.is_road_waypoint_tile(tile)
            && world.get_station_index(tile)
                == crate::base_station_base::index(self.links().graphs, st)
    }
    /// `MakeStationAreaSmaller`: shrink `ta` while one of its edges has no
    /// tile for which `func` holds.
    fn make_station_area_smaller(
        &self,
        mut ta: TileArea,
        func: impl Fn(TileIndex) -> bool,
    ) -> TileArea {
        'restart: loop {
            /* too small? */
            if ta.w == 0 || ta.h == 0 {
                return TileArea {
                    tile: TileIndex::INVALID_TILE,
                    w: 0,
                    h: 0,
                };
            }
            /* check the left side, x = constant, y changes;
             * check the right side, x = constant, y changes;
             * check the upper side, y = constant, x changes;
             * check the lower side, y = constant, x changes */
            for (x, vertical) in [
                (0, true),
                (i32::from(ta.w) - 1, true),
                (0, false),
                (i32::from(ta.h) - 1, false),
            ] {
                let size = if vertical { ta.h } else { ta.w };
                let mut found = false;
                for i in 0..size {
                    let tile = if vertical {
                        ta.tile + self.map().diff(x, i32::from(i))
                    } else {
                        ta.tile + self.map().diff(i32::from(i), x)
                    };
                    if func(tile) {
                        found = true;
                        break;
                    }
                }
                /* the side is unused? */
                if !found {
                    if vertical {
                        if x == 0 {
                            ta.tile += self.map().diff(1, 0);
                        }
                        ta.w -= 1;
                    } else {
                        if x == 0 {
                            ta.tile += self.map().diff(0, 1);
                        }
                        ta.h -= 1;
                    }
                    continue 'restart;
                }
            }
            return ta;
        }
    }
}
/// `CmdMoveStationName` and `CmdMoveWaypointName`'s check for another
/// station whose base tile is `tile`.
struct SignSearch {
    station: *mut BaseStation,
    tile: TileIndex,
    other: bool,
}
impl SignSearch {
    /// Record whether `st` is another station whose base tile is the searched tile.
    fn visit(&mut self, st: *mut BaseStation) {
        if !st.is_null() && st != self.station && base_station_base::xy(st) == self.tile {
            self.other = true;
        }
    }
}
/// # Safety
/// Native result, serialized map/pool and borrowed UTF-8 bytes remain live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_rename(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    text: *const u8,
    length: usize,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_rename_station(
        c.c(out),
        DoCommandFlags::from_base(flags),
        CmdRenameStation {
            station_id: StationID::from_base(id),
            text,
            length,
        },
    );
}
/// # Safety
/// Tables and native result are live for the synchronous serialized entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_move_name(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
    tile: u32,
) -> u16 {
    let c = unsafe { Ctx::new(s) };
    c.cmd_move_station_name(
        c.c(out),
        DoCommandFlags::from_base(flags),
        CmdMoveStationName {
            station_id: StationID::from_base(id),
            tile: TileIndex::from_base(tile),
        },
    )
    .base()
}
/// # Safety
/// Tables and native result are live for the synchronous serialized entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_open_close_airport(
    s: *const CommandServicesTable,
    out: *mut CommandCost,
    flags: u16,
    id: u16,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_open_close_airport(
        c.c(out),
        DoCommandFlags::from_base(flags),
        CmdOpenCloseAirport {
            station_id: StationID::from_base(id),
        },
    );
}

/// `CmdBuildRailStation`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRailStation {
    /// Northern most position of station dragging/placement.
    pub(crate) tile_org: TileIndex,
    /// Railtype.
    pub(crate) rt: RailType,
    /// Orientation (Axis).
    pub(crate) axis: Axis,
    /// Number of tracks.
    pub(crate) numtracks: u8,
    /// Platform length.
    pub(crate) plat_len: u8,
    /// Custom station class.
    pub(crate) spec_class: StationClassID,
    /// Custom station id.
    pub(crate) spec_index: u16,
    /// Station ID to join (`NEW_STATION` if build new one).
    pub(crate) station_to_join: StationID,
    /// Allow stations directly adjacent to other stations.
    pub(crate) adjacent: bool,
}

impl PackCommand for CmdBuildRailStation {
    const PACKED_SIZE: usize = 15;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile_org.base())
            .write_u8(self.rt.to_underlying())
            .write_u8(self.axis.to_underlying())
            .write_u8(self.numtracks)
            .write_u8(self.plat_len)
            .write_u16(self.spec_class.to_underlying())
            .write_u16(self.spec_index)
            .write_u16(self.station_to_join.base())
            .write_bool(self.adjacent);
    }
}

impl Ctx<'_> {
    fn rail(&self) -> &RailCommandServices {
        unsafe { &*self.s.rail }
    }
    fn rail_map(&self) -> &crate::services::RailMapServices {
        unsafe { &*self.rail().rail }
    }
    /// `CheckIfAuthorityAllowsNewStation`.
    fn check_if_authority_allows_new_station(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        unsafe {
            crate::town::check_if_authority_allows_new_station(
                &*self.s.authority,
                &*self.s.shared,
                &*self.s.cost,
                out.0,
                tile,
                flags,
            );
        }
    }
    /// `IsRailStationTile`.
    fn is_rail_station_tile(&self, tile: TileIndex) -> bool {
        crate::map_func::World::new(self.shared).is_rail_station_tile(tile)
    }
    /// `GetRailStationAxis`.
    fn get_rail_station_axis(&self, tile: TileIndex) -> Axis {
        crate::map_func::World::new(self.shared).get_rail_station_axis(tile)
    }
    /// `HasStationReservation`.
    fn has_station_reservation(&self, tile: TileIndex) -> bool {
        crate::map_func::World::new(self.shared).has_station_reservation(tile)
    }
    /// `IsStationTileBlocked`.
    fn is_station_tile_blocked(&self, tile: TileIndex) -> bool {
        crate::map_func::World::new(self.shared).is_station_tile_blocked(tile)
    }
    /// `!IsValidTile(tile) || TileAddWrap(tile, w - 1, h - 1) == INVALID_TILE`
    /// negated: whether the first tile and the last tile are valid.
    fn first_and_last_tile_valid(&self, tile: TileIndex, w: u16, h: u16) -> bool {
        crate::map_func::World::new(self.shared).is_valid_tile(tile)
            && self.map().tile_add_wrap(
                tile,
                i32::from(w) - 1,
                i32::from(h) - 1,
                crate::map_func::World::new(self.shared).size_y(),
                (self.world().environment.freeform_edges)(),
            ) != TileIndex::INVALID_TILE
    }
    /// The path reservation context of the train table.
    fn reservation(&self) -> crate::train_reservation::Game<'_> {
        // SAFETY: The immutable train table outlives every synchronous entry.
        crate::train_reservation::Game::new(unsafe { &*self.s.train }, self.shared)
    }
    /// `FreeTrainReservation`: clear platform reservation during station
    /// building/removing.
    fn free_train_reservation(&self, v: *mut crate::services::Train) {
        crate::train_reservation::free_train_track_reservation(
            &self.reservation(),
            crate::pbs::Pbs::acquire(self.shared).handle(v),
        );
        self.set_platform_reservation_at(v, false, false);
        let v = unsafe { (self.s.last_train)(v) };
        self.set_platform_reservation_at(v, true, false);
    }
    /// `RestoreTrainReservation`: restore platform reservation during station
    /// building/removing.
    fn restore_train_reservation(&self, v: *mut crate::services::Train) {
        self.set_platform_reservation_at(v, false, true);
        crate::train_reservation::try_path_reserve(
            &self.reservation(),
            crate::pbs::Pbs::acquire(self.shared).handle(v),
            true,
            true,
        );
        let v = unsafe { (self.s.last_train)(v) };
        self.set_platform_reservation_at(v, true, true);
    }
    /// `if (IsRailStationTile(v->tile)) SetRailStationPlatformReservation(v->tile,
    /// TrackdirToExitdir(td), b)`, with `td` the vehicle trackdir, reversed when
    /// `reverse`.
    fn set_platform_reservation_at(&self, v: *mut crate::services::Train, reverse: bool, b: bool) {
        let handle = crate::pbs::Pbs::acquire(self.shared).handle(v);
        // The reached platform update always supplies a live train shell.
        let vehicle = handle.vehicle();
        let tile = vehicle.tile();
        if self.is_rail_station_tile(tile) {
            // SAFETY: The immutable train table outlives every synchronous entry.
            let td =
                crate::train::get_vehicle_trackdir(unsafe { &*self.s.train }, self.shared, handle);
            let td = if reverse { reverse_trackdir(td) } else { td };
            crate::pbs::Pbs::acquire(self.shared).set_rail_station_platform_reservation(
                tile,
                crate::track_func::trackdir_to_exitdir(td),
                b,
            );
        }
    }
    /// `CheckFlatLandRailStation`'s overbuilding of an existing plain rail
    /// tile with a valid railtype; true when the check is complete.
    fn overbuild_rail_tile(&self, context: RailOverbuild<'_>) -> bool {
        let RailOverbuild {
            cost,
            ret,
            tile_cur,
            rt,
            invalid_dirs,
            flags,
            affected_vehicles,
        } = context;
        let world = crate::map_func::World::new(self.shared);
        if rt != RailType::INVALID_RAILTYPE && world.is_plain_rail_tile(tile_cur) {
            /* Don't overbuild signals. */
            if world.has_signals(tile_cur) {
                cost.error(STR_ERROR_MUST_REMOVE_SIGNALS_FIRST);
                return true;
            }
            /* The current rail type must have power on the to-be-built type (e.g. convert normal rail to electrified rail). */
            if crate::rail::has_power_on_rail(self.shared, world.get_rail_type(tile_cur), rt) {
                let mut tracks = world.get_track_bits(tile_cur);
                let track = crate::track_func::remove_first_track(&mut tracks);
                let expected_track = if invalid_dirs.test(DiagDirection::DIAGDIR_NE) {
                    Track::TRACK_X
                } else {
                    Track::TRACK_Y
                };
                /* The existing track must align with the desired station axis. */
                if tracks == TrackBits::TRACK_BIT_NONE && track == expected_track {
                    self.overbuild_rail_track(cost, ret, tile_cur, track, flags, affected_vehicles);
                    /* With DoCommandFlags{flags}.Reset(DoCommandFlag::Execute) CmdLandscapeClear would fail since the rail still exists */
                    return true;
                }
            }
        }
        false
    }
    /// `CheckFlatLandRailStation`'s overbuilding of the one aligned track:
    /// note a train reserving it, then `CMD_REMOVE_SINGLE_RAIL` and add its cost.
    fn overbuild_rail_track(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile_cur: TileIndex,
        track: Track,
        flags: DoCommandFlags,
        affected_vehicles: &mut Vec<*mut crate::services::Train>,
    ) {
        /* Check for trains having a reservation for this tile. */
        if has_bit(
            crate::pbs::Pbs::acquire(self.shared)
                .get_reserved_trackbits(tile_cur)
                .to_underlying(),
            track.to_underlying(),
        ) {
            let v = crate::pbs::Pbs::acquire(self.shared)
                .get_train_for_reservation(tile_cur, track)
                .shell()
                .cast::<crate::services::Train>();
            if !v.is_null() {
                affected_vehicles.push(v);
            }
        }
        // SAFETY: the rail table has process lifetime; `ret` is this entry's live result.
        unsafe {
            crate::rail_cmd::remove_single_rail_command(
                self.s.rail,
                ret,
                flags,
                crate::rail_cmd::CmdRemoveSingleRail {
                    tile: tile_cur,
                    track,
                },
            );
        }
        if ret.failed() {
            return cost.take(ret);
        }
        cost.add_cost(ret.get_cost());
    }
    /// `CheckFlatLandRailStation`: checks if a rail station can be built at the
    /// given tile.
    fn check_flat_land_rail_station(&self, context: RailStationLandCheck<'_>) {
        let RailStationLandCheck {
            cost,
            ret,
            tile_cur,
            north_tile,
            allowed_z,
            flags,
            axis,
            station,
            rt,
            affected_vehicles,
            spec_class,
            spec_index,
            plat_len,
            numtracks,
        } = context;
        let invalid_dirs = crate::direction_func::axis_to_diag_dirs(axis);
        let statspec = StationClass::get(spec_class).get_spec(u32::from(spec_index));
        let slope_cb = !statspec.is_null()
            && read_field!(statspec, callback_mask).test(StationCallbackMask::SlopeCheck);
        self.check_buildable(ret, tile_cur, invalid_dirs, allowed_z, false, false);
        if ret.failed() {
            return cost.take(ret);
        }
        cost.set(0);
        cost.add_cost(ret.get_cost());
        if slope_cb {
            /* Do slope check if requested. */
            crate::newgrf_station::perform_station_tile_slope_check(
                ret.0, north_tile, tile_cur, statspec, axis, plat_len, numtracks,
            );
            if ret.failed() {
                return cost.take(ret);
            }
        }
        /* if station is set, then we have special handling to allow building on top of already existing stations.
         * so station points to StationID::Invalid() if we can build on any station.
         * Or it points to a station if we're only allowed to build on exactly that station. */
        let world = crate::map_func::World::new(self.shared);
        if world.kind(tile_cur) == TileType::MP_STATION {
            if !world.is_rail_station(tile_cur) {
                return self.auto_clear(cost, tile_cur); // get error message
            }
            let st = world.get_station_index(tile_cur);
            if *station == StationID::Invalid {
                *station = st;
            } else if *station != st {
                cost.error(STR_ERROR_ADJOINS_MORE_THAN_ONE_EXISTING);
            }
        } else {
            /* If we are building a station with a valid railtype, we may be able to overbuild an existing rail tile. */
            if self.overbuild_rail_tile(RailOverbuild {
                cost,
                ret,
                tile_cur,
                rt,
                invalid_dirs,
                flags,
                affected_vehicles,
            }) {
                return;
            }
            crate::landscape_cmd::clear_command(self.command, ret.0, tile_cur, flags);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());
        }
    }
    /// `CalculateRailStationCost`: calculates cost of new rail stations within
    /// the area; `context.cost` is the accumulated cost.
    fn calculate_rail_station_cost(&self, context: RailStationCost<'_>) {
        let RailStationCost {
            cost,
            ret,
            tile_area,
            flags,
            axis,
            station,
            rt,
            affected_vehicles,
            spec_class,
            spec_index,
            plat_len,
            numtracks,
        } = context;
        cost.set(0);
        let mut length_price_ready = true;
        let mut tracknum = 0_u8;
        let mut allowed_z = -1;
        for cur_tile in tile_area.tiles(self.map()) {
            /* Clear the land below the station. */
            // CheckFlatLandRailStation uses both native slots; its result is
            // left in `cost`, and the accumulated amount is restored after.
            let saved = cost.get_cost();
            self.check_flat_land_rail_station(RailStationLandCheck {
                cost,
                ret,
                tile_cur: cur_tile,
                north_tile: tile_area.tile,
                allowed_z: &mut allowed_z,
                flags,
                axis,
                station: &mut *station,
                rt,
                affected_vehicles: &mut *affected_vehicles,
                spec_class,
                spec_index,
                plat_len,
                numtracks,
            });
            if cost.failed() {
                return;
            }
            let ret_cost = cost.get_cost();
            cost.set(saved);
            /* Only add _price[PR_BUILD_STATION_RAIL_LENGTH] once for each valid plat_len. */
            if tracknum == numtracks {
                length_price_ready = true;
                tracknum = 0;
            } else {
                tracknum = tracknum.wrapping_add(1);
            }
            /* AddCost for new or rotated rail stations. */
            if !self.is_rail_station_tile(cur_tile) || self.get_rail_station_axis(cur_tile) != axis
            {
                cost.add_cost(ret_cost);
                cost.add_cost(crate::company::price(Price::PR_BUILD_STATION_RAIL));
                cost.add_cost(crate::rail::rail_build_cost(self.shared, rt));
                if length_price_ready {
                    cost.add_cost(crate::company::price(Price::PR_BUILD_STATION_RAIL_LENGTH));
                    length_price_ready = false;
                }
            }
        }
    }
    /// `GetStationTileFlags`: get station tile flags for the given `StationGfx`.
    fn get_station_tile_flags(gfx: StationGfx, statspec: *const StationSpec) -> TileFlags {
        /* Default stations do not draw pylons under roofs (gfx >= 4) */
        if statspec.is_null() || usize::from(gfx.base()) >= tile_flag_count(statspec) {
            return if gfx.base() < 4 {
                TileFlags::from_element(TileFlag::Pylons)
            } else {
                TileFlags::EMPTY
            };
        }
        // SAFETY: The module's contract: the spec is live, and `gfx` is below the count.
        unsafe { (&(*statspec).tileflags)[usize::from(gfx.base())] }
    }
    /// `SetRailStationTileFlags`: set rail station tile flags for the given tile.
    fn set_rail_station_tile_flags(&self, tile: TileIndex, statspec: *const StationSpec) {
        let flags = Self::get_station_tile_flags(
            crate::map_func::World::new(self.shared).get_station_gfx(tile),
            statspec,
        );
        (self.s.set_tile_flags)(
            tile.base(),
            flags.test(TileFlag::Blocked),
            flags.test(TileFlag::Pylons),
            !flags.test(TileFlag::NoWires),
        );
    }
    /// `RailStationTileLayout::Iterator::operator*`: the layout piece at
    /// `position` of a station `platforms` tracks by `length` tiles.
    fn rail_station_tile_layout_gfx(
        layout: crate::services::ByteSpan,
        position: u32,
        platforms: u8,
        length: u8,
    ) -> StationGfx {
        /* Use predefined layout if it exists. Mask bit zero which will indicate axis. */
        if layout.size != 0 {
            return StationGfx::from_base(
                unsafe { layout.data.add(position as usize).read() } & !1,
            );
        }
        let length = u32::from(length);
        let platforms = u32::from(platforms);
        if length == 1 {
            /* Special case for 1-long platforms, all bare platforms except one small building. */
            return StationGfx::from_base(if position == (platforms - 1) / 2 {
                2
            } else {
                0
            });
        }
        if position < length && platforms % 2 == 1 {
            /* Number of tracks is odd, make the first platform bare with a small building. */
            return StationGfx::from_base(if position == (length - 1) / 2 { 2 } else { 0 });
        }
        if length > 4 && (position.is_multiple_of(length) || position % length == length - 1) {
            /* Station is longer than 4 tiles, place bare platforms at either end. */
            return StationGfx::from_base(0);
        }
        /* None of the above so must be north or south part of larger station. */
        StationGfx::from_base(if (position / length) % 2 == platforms % 2 {
            4
        } else {
            6
        })
    }
    /// `IsRailStationBridgeAboveOk`: test if a rail station can be built below
    /// a bridge.
    fn is_rail_station_bridge_above_ok(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        spec: *const StationSpec,
        station_type: StationType,
        layout: StationGfx,
    ) {
        let world = crate::map_func::World::new(self.shared);
        if !world.is_bridge_above(tile) {
            return out.zero();
        }
        let rampsouth = world.get_southern_bridge_end(tile);
        let bridgeable_info = if spec.is_null() {
            (self.s.default_bridge_info)(station_type.to_underlying()).as_slice()
        } else {
            // SAFETY: The module's contract: a non-null spec is live, and its vector does not
            // change while the check reads it.
            unsafe { (*spec).bridgeable_info.as_slice() }
        };
        self.is_station_bridge_above_ok(StationBridgeCheck {
            out,
            tile,
            bridgeable_info,
            station_type,
            layout,
            bridge_height: world.get_bridge_height(rampsouth),
            disallowed_msg: STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
        });
    }
    /// `CmdBuildRailStation`'s final step: check whether we need to expand the
    /// reservation of trains already on the station.
    fn expand_platform_reservations(&self, tile_org: TileIndex, axis: Axis, numtracks: u8) {
        let update_reservation_area = if axis == Axis::AXIS_X {
            TileArea {
                tile: tile_org,
                w: 1,
                h: u16::from(numtracks),
            }
        } else {
            TileArea {
                tile: tile_org,
                w: u16::from(numtracks),
                h: 1,
            }
        };
        let world = crate::map_func::World::new(self.shared);
        for tile in update_reservation_area.tiles(self.map()) {
            /* Don't even try to make eye candy parts reserved. */
            if self.is_station_tile_blocked(tile) {
                continue;
            }
            let dir = axis_to_diag_dir(axis);
            let tile_offset = self.map().tile_offs_by_diag_dir(dir).cast_unsigned();
            let mut platform_begin = tile;
            let mut platform_end = tile;
            /* We can only account for tiles that are reachable from this tile, so ignore primarily blocked tiles while finding the platform begin and end. */
            let mut next_tile = platform_begin - tile_offset;
            while world.is_compatible_train_station_tile(next_tile, platform_begin) {
                platform_begin = next_tile;
                next_tile = next_tile - tile_offset;
            }
            let mut next_tile = platform_end + tile_offset;
            while world.is_compatible_train_station_tile(next_tile, platform_end) {
                platform_end = next_tile;
                next_tile = next_tile + tile_offset;
            }
            /* If there is at least on reservation on the platform, we reserve the whole platform. */
            let mut reservation = false;
            let mut t = platform_begin;
            while !reservation && t <= platform_end {
                reservation = self.has_station_reservation(t);
                t = t + tile_offset;
            }
            if reservation {
                crate::pbs::Pbs::acquire(self.shared).set_rail_station_platform_reservation(
                    platform_begin,
                    dir,
                    true,
                );
            }
        }
    }
    /// `CmdBuildRailStation`: build rail station.
    fn cmd_build_rail_station(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildRailStation,
    ) {
        let CmdBuildRailStation {
            tile_org,
            rt,
            axis,
            numtracks,
            plat_len,
            spec_class,
            spec_index,
            mut station_to_join,
            adjacent,
        } = args;
        crate::witness::hit(crate::witness::STATION_CMD_BUILD_RAIL);
        /* Does the authority allow this? */
        self.check_if_authority_allows_new_station(cost, tile_org, flags);
        if cost.failed() {
            return;
        }
        if !crate::rail::val_param_rail_type(self.shared, rt) || !is_valid_axis(axis) {
            return crate::command_func::cmd_error(cost);
        }
        /* Check if the given station class is valid */
        if u32::from(spec_class.to_underlying()) >= StationClass::get_class_count() {
            return crate::command_func::cmd_error(cost);
        }
        let cls = StationClass::get(spec_class);
        if crate::newgrf_station::is_waypoint_class(cls.global_id()) {
            return crate::command_func::cmd_error(cost);
        }
        if u32::from(spec_index) >= cls.get_spec_count() {
            return crate::command_func::cmd_error(cost);
        }
        if plat_len == 0 || numtracks == 0 {
            return crate::command_func::cmd_error(cost);
        }
        let (w_org, h_org) = if axis == Axis::AXIS_X {
            (plat_len, numtracks)
        } else {
            (numtracks, plat_len)
        };
        /* Check if the first tile and the last tile are valid */
        if !self.first_and_last_tile_valid(tile_org, u16::from(w_org), u16::from(h_org)) {
            return crate::command_func::cmd_error(cost);
        }
        let reuse = station_to_join != StationID::NEW_STATION;
        if !reuse {
            station_to_join = StationID::Invalid;
        }
        let distant_join = station_to_join != StationID::Invalid;
        if distant_join
            && (!(self.s.distant_join)() || self.full_station(station_to_join).is_null())
        {
            return crate::command_func::cmd_error(cost);
        }
        let station_spread = (self.s.spread)();
        if h_org > station_spread || w_org > station_spread {
            return crate::command_func::cmd_error(cost);
        }
        /* these values are those that will be stored in train_tile and station_platforms */
        let mut new_location = TileArea {
            tile: tile_org,
            w: u16::from(w_org),
            h: u16::from(h_org),
        };
        /* Make sure the area below consists of clear tiles. (OR tiles belonging to a certain rail station) */
        let mut est = StationID::Invalid;
        let mut affected_vehicles = Vec::new();
        /* Add construction and clearing expenses. */
        self.calculate_rail_station_cost(RailStationCost {
            cost,
            ret,
            tile_area: new_location,
            flags,
            axis,
            station: &mut est,
            rt,
            affected_vehicles: &mut affected_vehicles,
            spec_class,
            spec_index,
            plat_len,
            numtracks,
        });
        if cost.failed() {
            return;
        }
        let st = self.find_joining_base_station(JoiningStation {
            out: ret,
            existing_station: est,
            station_to_join,
            adjacent,
            ta: new_location,
            waypoint: false,
            road: false,
            error_message: STR_ERROR_MUST_REMOVE_RAILWAY_STATION_FIRST,
        });
        if ret.failed() {
            return cost.take(ret);
        }
        let st = self.build_station_part(
            ret,
            st,
            flags,
            reuse,
            new_location,
            StationNaming::STATIONNAMING_RAIL,
        );
        if ret.failed() {
            return cost.take(ret);
        }
        if !st.is_null() && self.s.train_station(st).tile != TileIndex::INVALID_TILE {
            new_location = self.can_expand_rail_station(ret, st, new_location);
            if ret.failed() {
                return cost.take(ret);
            }
        }
        let statspec = StationClass::get(spec_class).get_spec(u32::from(spec_index));
        let tile_delta = self.map().offs_by_axis(axis).cast_unsigned(); // offset to go to the next platform tile
        let track_delta = self.map().offs_by_axis(other_axis(axis)).cast_unsigned(); // offset to go to the next track
        let layout = rail_station_tile_layout(statspec, numtracks, plat_len);
        for i in 0..numtracks {
            let tile_track = tile_org + u32::from(i).wrapping_mul(track_delta);
            for j in 0..plat_len {
                let tile = tile_track + u32::from(j).wrapping_mul(tile_delta);
                /* Don't check the layout if there's no bridge above anyway. */
                if !crate::map_func::World::new(self.shared).is_bridge_above(tile) {
                    continue;
                }
                let position = u32::from(i) * u32::from(plat_len) + u32::from(j);
                let mut gfx = StationGfx::from_base(
                    Self::rail_station_tile_layout_gfx(layout, position, numtracks, plat_len)
                        .base()
                        .wrapping_add(axis.to_underlying()),
                );
                if !statspec.is_null() {
                    let platinfo = crate::newgrf_station::get_platform_info(
                        Axis::AXIS_X,
                        gfx.base(),
                        i32::from(plat_len),
                        i32::from(numtracks),
                        i32::from(j),
                        i32::from(i),
                        false,
                    );
                    /* As the station is not yet completely finished, the station does not yet exist. */
                    let callback = crate::newgrf_station::get_station_callback(
                        CallbackID::CBID_STATION_BUILD_TILE_LAYOUT,
                        platinfo,
                        0,
                        statspec,
                        std::ptr::null_mut(),
                        TileIndex::INVALID_TILE,
                        crate::newgrf_spritegroup::RegisterSpan::EMPTY,
                    );
                    if callback != CALLBACK_FAILED && u8::try_from(callback).is_ok() {
                        gfx = StationGfx::from_base(
                            (callback as u8 & !1).wrapping_add(axis.to_underlying()),
                        );
                    }
                }
                self.is_rail_station_bridge_above_ok(ret, tile, statspec, StationType::Rail, gfx);
                if ret.failed() {
                    return cost.take(ret);
                }
            }
        }
        /* Check if we can allocate a custom stationspec to this station */
        let specindex = crate::station_association::allocate(self.s.rail_association, statspec, st);
        if !specindex.valid {
            return cost.error(STR_ERROR_TOO_MANY_STATION_SPECS);
        }
        if !statspec.is_null() {
            /* Perform NewStation checks */

            /* Check if the station size is permitted */
            if has_bit(
                read_field!(statspec, disallowed_platforms),
                (numtracks - 1).min(7),
            ) {
                return cost.error(STR_ERROR_STATION_DISALLOWED_NUMBER_TRACKS);
            }
            if has_bit(
                read_field!(statspec, disallowed_lengths),
                (plat_len - 1).min(7),
            ) {
                return cost.error(STR_ERROR_STATION_DISALLOWED_LENGTH);
            }
            /* Check if the station is buildable */
            if read_field!(statspec, callback_mask).test(StationCallbackMask::Avail) {
                let cb_res = crate::newgrf_station::get_station_callback(
                    CallbackID::CBID_STATION_AVAILABILITY,
                    0,
                    0,
                    statspec,
                    std::ptr::null_mut(),
                    TileIndex::INVALID_TILE,
                    crate::newgrf_spritegroup::RegisterSpan::EMPTY,
                );
                if cb_res != CALLBACK_FAILED
                    && !crate::newgrf_commons::convert_8bit_boolean_callback(
                        // SAFETY: A spec's file is live while the spec is, and the original
                        // dereferences it.
                        unsafe {
                            crate::newgrf::GRFFileRef::of(
                                self.shared,
                                (*statspec).grf_prop.grffile.cast(),
                            )
                        },
                        CallbackID::CBID_STATION_AVAILABILITY,
                        cb_res,
                    )
                {
                    return crate::command_func::cmd_error(cost);
                }
            }
        }
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        (self.s.set_train_area)(st, new_location);
        crate::station_lifecycle::add_facility(
            st,
            StationFacility::Train,
            new_location.tile,
            unsafe { &*self.s.lifecycle },
        );
        self.before_add_rect(
            ret,
            st,
            TileArea {
                tile: tile_org,
                w: u16::from(w_org),
                h: u16::from(h_org),
            },
            StationRectMode::ADD_TRY,
        );
        crate::station_association::assign(self.s.rail_association, statspec, st, specindex.value);
        if !statspec.is_null() {
            /* Include this station spec's animation trigger bitmask
             * in the station's cached copy. */
            (unsafe { &*self.s.rail_association }.rail_triggers)(
                st,
                read_field!(statspec, animation.triggers).base(),
            );
        }
        let track = crate::track_func::axis_to_track(axis);
        let owner = CompanyID::from_base((self.world().station_owner)(st));
        let infrastructure = CompanyInfrastructure::get(self.shared, owner);
        let index = crate::base_station_base::index(self.links().graphs, st);
        let mut tile_track = tile_org;
        for i in 0..numtracks {
            let mut tile = tile_track;
            for j in 0..plat_len {
                let position = u32::from(i) * u32::from(plat_len) + u32::from(j);
                if self.is_rail_station_tile(tile) && self.has_station_reservation(tile) {
                    /* Check for trains having a reservation for this tile. */
                    let v = crate::pbs::Pbs::acquire(self.shared)
                        .get_train_for_reservation(
                            tile,
                            crate::track_func::axis_to_track(
                                crate::direction_type::Axis::from_underlying(
                                    self.get_rail_station_axis(tile).to_underlying(),
                                ),
                            ),
                        )
                        .shell()
                        .cast::<crate::services::Train>();
                    if !v.is_null() {
                        affected_vehicles.push(v);
                        self.free_train_reservation(v);
                    }
                }
                /* Railtype can change when overbuilding. */
                if self.is_rail_station_tile(tile) {
                    if !self.is_station_tile_blocked(tile) {
                        unsafe {
                            CompanyInfrastructure::add_rail(
                                infrastructure,
                                crate::map_func::World::new(self.shared).get_rail_type(tile),
                                u32::MAX,
                            );
                        };
                    }
                    unsafe {
                        CompanyInfrastructure::add_station(infrastructure, u32::MAX);
                    };
                }
                /* Remove animation if overbuilding */
                crate::animated_tile::delete_animated_tile(tile, false);
                let old_specindex =
                    if crate::map_func::World::new(self.shared).has_station_tile_rail(tile) {
                        crate::station_map::get_custom_station_spec_index(self.s, tile)
                    } else {
                        0
                    };
                let gfx = Self::rail_station_tile_layout_gfx(layout, position, numtracks, plat_len);
                (self.s.make_rail_station)(
                    tile.base(),
                    owner.base(),
                    index.base(),
                    axis.to_underlying(),
                    gfx.base(),
                    rt.to_underlying(),
                );
                /* Free the spec if we overbuild something */
                crate::station_association::deallocate(self.s.rail_association, st, old_specindex);
                if statspec.is_null() {
                    (self.s.close_station_inspect)(tile.base());
                }
                (self.s.set_custom_rail_index)(tile.base(), specindex.value);
                (self.s.set_random_bits)(
                    tile.base(),
                    gb((self.shared.random)(self.shared.context), 0, 4) as u8,
                );
                crate::map_func::World::new(self.shared).set_animation_frame(tile, 0);
                if !statspec.is_null() {
                    /* Use a fixed axis for GetPlatformInfo as our platforms / numtracks are always the right way around */
                    let platinfo = crate::newgrf_station::get_platform_info(
                        Axis::AXIS_X,
                        crate::map_func::World::new(self.shared)
                            .get_station_gfx(tile)
                            .base(),
                        i32::from(plat_len),
                        i32::from(numtracks),
                        i32::from(j),
                        i32::from(i),
                        false,
                    );
                    /* As the station is not yet completely finished, the station does not yet exist. */
                    let callback = crate::newgrf_station::get_station_callback(
                        CallbackID::CBID_STATION_BUILD_TILE_LAYOUT,
                        platinfo,
                        0,
                        statspec,
                        std::ptr::null_mut(),
                        tile,
                        crate::newgrf_spritegroup::RegisterSpan::EMPTY,
                    );
                    if callback != CALLBACK_FAILED {
                        if u8::try_from(callback).is_ok() {
                            crate::map_func::World::new(self.shared).set_station_gfx(
                                tile,
                                crate::station_map::StationGfx::from_base(
                                    (callback as u8 & !1).wrapping_add(axis.to_underlying()),
                                ),
                            );
                        } else {
                            crate::newgrf_commons::error_unknown_callback_result(
                                read_field!(statspec, grf_prop.grfid),
                                CallbackID::CBID_STATION_BUILD_TILE_LAYOUT,
                                callback,
                            );
                        }
                    }
                    /* Trigger station animation -- after building? */
                    crate::newgrf_station::trigger_station_animation(
                        st,
                        tile,
                        StationAnimationTrigger::Built,
                        CargoType::INVALID_CARGO,
                    );
                }
                self.set_rail_station_tile_flags(tile, statspec);
                if !self.is_station_tile_blocked(tile) {
                    unsafe {
                        CompanyInfrastructure::add_rail(infrastructure, rt, 1);
                    };
                }
                unsafe {
                    CompanyInfrastructure::add_station(infrastructure, 1);
                };
                tile = tile + tile_delta;
            }
            self.signals().add_track_to_signal_buffer(
                tile_track,
                track,
                CompanyID::from_base((self.shared.current_company)()),
            );
            crate::rail_yapf::yapf_notify_track_layout_change(tile_track, track);
            tile_track = tile_track + track_delta;
        }
        for v in affected_vehicles {
            /* Restore reservations of trains. */
            self.restore_train_reservation(v);
        }
        self.expand_platform_reservations(tile_org, axis, numtracks);
        (self.world().mark_tiles)(st, false);
        self.after_station_tile_set_change(st, true, StationType::Rail);
    }
}
/// # Safety
/// Native tables, cost slots and serialized world remain live for this entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_build_rail(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    rt: u8,
    axis: u8,
    tracks: u8,
    length: u8,
    class: u16,
    index: u16,
    target: u16,
    adjacent: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_rail_station(
        c.c(cost),
        c.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildRailStation {
            tile_org: TileIndex::from_base(tile),
            rt: RailType::from_underlying(rt),
            axis: Axis::from_underlying(axis),
            numtracks: tracks,
            plat_len: length,
            spec_class: StationClassID::from_underlying(class),
            spec_index: index,
            station_to_join: StationID::from_base(target),
            adjacent,
        },
    );
}
/// # Safety
/// Native tables, tile and optional immutable station spec are valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_set_rail_flags(
    s: *const CommandServicesTable,
    tile: u32,
    spec: *const StationSpec,
) {
    unsafe { Ctx::new(s) }.set_rail_station_tile_flags(TileIndex::from_base(tile), spec);
}

/// `CmdRemoveFromRailStation` and `CmdRemoveFromRailWaypoint`'s arguments.
#[derive(Clone, Copy)]
struct CmdRemoveFromRailBaseStation {
    /// Tile of station piece to remove.
    start: TileIndex,
    /// Other edge of the rect to remove.
    end: TileIndex,
    /// If set keep the rail.
    keep_rail: bool,
    /// Whether this is `CmdRemoveFromRailWaypoint`.
    waypoint: bool,
}

impl Ctx<'_> {
    fn signals(&self) -> crate::signal::Context {
        crate::signal::Context {
            shared: self.s.shared,
            rail: self.rail().rail,
            native: self.rail().signal,
        }
    }
    /// A nested `Command<...>::Do(flags, tile, ...)` running `body` with the
    /// nested command's flags.
    fn nested(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        mut body: impl FnMut(DoCommandFlags),
    ) {
        crate::command::command_do(self.command, out, tile, flags, |flags| {
            body(flags);
        });
    }
    /// `PR_CLEAR_WAYPOINT_RAIL` or `PR_CLEAR_STATION_RAIL`.
    fn rail_removal_cost(waypoint: bool) -> i64 {
        crate::company::price(if waypoint {
            Price::PR_CLEAR_WAYPOINT_RAIL
        } else {
            Price::PR_CLEAR_STATION_RAIL
        })
    }
    /// `RemoveFromRailBaseStation`'s execution for one rail station tile.
    /// Returns the train whose reservation was freed, for the caller to restore.
    fn remove_rail_station_tile(
        &self,
        st: *mut BaseStation,
        tile: TileIndex,
        keep_rail: bool,
    ) -> *mut crate::services::Train {
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        /* read variables before the station tile is removed */
        let specindex = crate::station_map::get_custom_station_spec_index(self.s, tile);
        let world = crate::map_func::World::new(self.shared);
        let track = world.get_rail_station_track(tile);
        let owner = world.owner(tile);
        let rt = world.get_rail_type(tile);
        let mut v = std::ptr::null_mut();
        if self.has_station_reservation(tile) {
            v = crate::pbs::Pbs::acquire(self.shared)
                .get_train_for_reservation(tile, track)
                .shell()
                .cast::<crate::services::Train>();
            if !v.is_null() {
                self.free_train_reservation(v);
            }
        }
        let build_rail = keep_rail && !self.is_station_tile_blocked(tile);
        if !build_rail && !self.is_station_tile_blocked(tile) {
            unsafe {
                CompanyInfrastructure::add_rail(
                    {
                        if infrastructure_ptr.is_null() {
                            infrastructure_ptr = CompanyInfrastructure::get(self.shared, owner);
                        }
                        infrastructure_ptr
                    },
                    rt,
                    u32::MAX,
                );
            };
        }
        crate::ground::do_clear_square(tile, self.shared);
        (self.s.close_station_inspect)(tile.base());
        if build_rail {
            (self.rail_map().make_rail_normal)(
                tile.base(),
                owner.base(),
                crate::track_func::track_to_track_bits(track).to_underlying(),
                rt.to_underlying(),
            );
        }
        unsafe {
            CompanyInfrastructure::add_station(
                {
                    if infrastructure_ptr.is_null() {
                        infrastructure_ptr = CompanyInfrastructure::get(self.shared, owner);
                    }
                    infrastructure_ptr
                },
                u32::MAX,
            );
        };
        (self.command.infrastructure_dirty)(owner.base());
        self.after_remove_tile(st, tile);
        self.signals()
            .add_track_to_signal_buffer(tile, track, owner);
        crate::rail_yapf::yapf_notify_track_layout_change(tile, track);
        crate::station_association::deallocate(self.s.rail_association, st, specindex);
        v
    }
    /// `RemoveFromRailBaseStation`: remove a number of tiles from any rail
    /// station within the area; returns the stations affected.
    fn remove_from_rail_base_station(
        &self,
        context: RailStationRemoval<'_>,
    ) -> Vec<*mut BaseStation> {
        let RailStationRemoval {
            total_cost,
            ret,
            error,
            ta,
            flags,
            removal_cost,
            keep_rail,
            waypoint,
        } = context;
        crate::witness::hit(crate::witness::STATION_CMD_REMOVE_RAIL_AREA);
        /* Count of the number of tiles removed */
        let mut quantity = 0_i32;
        let mut affected_stations = Vec::new();
        total_cost.set(0);
        /* Accumulator for the errors seen during clearing. If no errors happen,
         * and the quantity is 0 there is no station. Otherwise it will be one
         * of the other error that got accumulated. */
        error.zero();
        /* Do the action for every tile into the area */
        for tile in ta.tiles(self.map()) {
            /* Make sure the specified tile is a rail station */
            if !crate::map_func::World::new(self.shared).has_station_tile_rail(tile) {
                continue;
            }
            /* If there is a vehicle on ground, do not allow to remove (flood) the tile */
            self.command.no_vehicle(ret.0, tile);
            error.add_cost_from(ret);
            if error.failed() {
                continue;
            }
            /* Check ownership of station */
            let id = crate::map_func::World::new(self.shared).get_station_index(tile);
            let st = if waypoint {
                self.waypoint(id)
            } else {
                self.full_station(id)
            };
            if st.is_null() {
                continue;
            }
            if CompanyID::from_base((self.shared.current_company)()) != CompanyID::OWNER_WATER {
                unsafe {
                    self.command.ownership(
                        ret.0,
                        CompanyID::from_base((self.world().station_owner)(st)),
                        TileIndex::from_base(0),
                    );
                }
                error.add_cost_from(ret);
                if error.failed() {
                    continue;
                }
            }
            /* If we reached here, the tile is valid so increase the quantity of tiles we will remove */
            quantity += 1;
            if keep_rail || self.is_station_tile_blocked(tile) {
                /* Don't refund the 'steel' of the track when we keep the
                 *  rail, or when the tile didn't have any rail at all. */
                total_cost.add_cost(crate::company::price(Price::PR_CLEAR_RAIL).saturating_neg());
            }
            if !flags.test(DoCommandFlag::Execute) {
                continue;
            }
            let v = self.remove_rail_station_tile(st, tile, keep_rail);
            crate::container_func::include(&mut affected_stations, &st);
            if !v.is_null() {
                self.restore_train_reservation(v);
            }
        }
        if quantity == 0 {
            if error.succeeded() {
                total_cost.error(STR_ERROR_THERE_IS_NO_STATION);
            } else {
                total_cost.take(error);
            }
            return affected_stations;
        }
        if error.failed() {
            crate::witness::hit(crate::witness::STATION_CMD_PARTIAL_RAIL);
        }
        for &st in &affected_stations {
            /* now we need to make the "spanned" area of the railway station smaller
             * if we deleted something at the edges.
             * we also need to adjust train_tile. */
            // `MakeRailStationAreaSmaller`.
            let train_station = self.make_station_area_smaller(self.s.train_station(st), |tile| {
                self.tile_belongs_to_rail_station(st, tile)
            });
            (self.s.set_train_area)(st, train_station);
            self.update_station_sign_coord(st);
            /* if we deleted the whole station, delete the train facility. */
            if train_station.tile == TileIndex::INVALID_TILE {
                (self.s.reset_facilities)(
                    st,
                    StationFacilities::from_element(StationFacility::Train).base(),
                );
                (self.s.orders_dirty)();
                (self.s.facility_widget)(st, StationType::Rail.to_underlying());
                (self.s.catchment_dirty)();
                (self.s.virtual_coord)(st);
                self.delete_station_if_empty(st);
            }
        }
        total_cost.add_cost(removal_cost.saturating_mul(i64::from(quantity)));
        affected_stations
    }
    /// `CmdRemoveFromRailStation` and `CmdRemoveFromRailWaypoint`: remove a
    /// single tile from a rail station or waypoint. This allows for
    /// custom-built stations with holes and weird layouts.
    fn cmd_remove_from_rail_base_station(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdRemoveFromRailBaseStation,
    ) {
        let CmdRemoveFromRailBaseStation {
            start,
            mut end,
            keep_rail,
            waypoint,
        } = args;
        if end == 0 {
            end = start;
        }
        let map_size = self.shared.map_size();
        if start >= map_size || end >= map_size {
            return crate::command_func::cmd_error(cost);
        }
        let affected_stations = self.remove_from_rail_base_station(RailStationRemoval {
            total_cost: cost,
            ret,
            error,
            ta: TileArea::from_corners(self.map(), map_size, start, end),
            flags,
            removal_cost: Self::rail_removal_cost(waypoint),
            keep_rail,
            waypoint,
        });
        if cost.failed() || waypoint {
            return;
        }
        /* Do all station specific functions here. */
        for st in affected_stations {
            if self.s.train_station(st).tile == TileIndex::INVALID_TILE {
                (self.s.facility_widget)(st, StationType::Rail.to_underlying());
            }
            (self.world().mark_tiles)(st, false);
            (self.s.catchment_dirty)();
            self.recompute_catchment(st, false);
        }
        /* Now apply the rail cost to the number that we deleted */
    }
    /// `RemoveRailStation(T *st, ...)`: remove a rail station/waypoint.
    fn remove_rail_station_of(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        flags: DoCommandFlags,
        st: *mut BaseStation,
        waypoint: bool,
    ) {
        /* Current company owns the station? */
        if CompanyID::from_base((self.shared.current_company)()) != CompanyID::OWNER_WATER {
            unsafe {
                self.command.ownership(
                    cost.0,
                    CompanyID::from_base((self.world().station_owner)(st)),
                    TileIndex::from_base(0),
                );
            }
            if cost.failed() {
                return;
            }
        }
        /* determine width and height of platforms */
        let ta = self.s.train_station(st);

        native_assert!(crate::map_func::World::new(self.shared).assertions() => ta.w != 0 && ta.h != 0);

        cost.set(0);
        /* clear all areas of the station */
        for tile in ta.tiles(self.map()) {
            /* only remove tiles that are actually train station tiles */
            if !self.tile_belongs_to_rail_station(st, tile) {
                continue;
            }
            let total = cost.get_cost();
            self.remove_from_rail_base_station(RailStationRemoval {
                total_cost: cost,
                ret,
                error,
                ta: TileArea { tile, w: 1, h: 1 },
                flags,
                removal_cost: Self::rail_removal_cost(waypoint),
                keep_rail: false,
                waypoint,
            });
            if cost.failed() {
                return;
            }
            let amount = cost.get_cost();
            cost.set(total);
            cost.add_cost(amount);
        }
    }
    /// `RemoveRailStation(TileIndex, ...)` and `RemoveRailWaypoint`.
    fn remove_rail_station(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        flags: DoCommandFlags,
        tile: TileIndex,
        waypoint: bool,
    ) {
        /* if there is flooding, remove platforms tile by tile */
        if CompanyID::from_base((self.shared.current_company)()) == CompanyID::OWNER_WATER {
            return self.nested(
                cost,
                tile,
                DoCommandFlags::from_element(DoCommandFlag::Execute),
                |flags| {
                    self.cmd_remove_from_rail_base_station(
                        cost,
                        ret,
                        error,
                        flags,
                        CmdRemoveFromRailBaseStation {
                            start: tile,
                            end: TileIndex::from_base(0),
                            keep_rail: false,
                            waypoint,
                        },
                    );
                },
            );
        }
        let id = crate::map_func::World::new(self.shared).get_station_index(tile);
        let st = if waypoint {
            self.waypoint(id)
        } else {
            self.full_station(id)
        };
        self.remove_rail_station_of(cost, ret, error, flags, st, waypoint);
        if !waypoint && flags.test(DoCommandFlag::Execute) {
            self.recompute_catchment(st, false);
        }
    }
}
/// # Safety
/// The three distinct native cost slots and all native tables remain live for this entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_remove_rail_area(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    error: *mut CommandCost,
    flags: u16,
    start: u32,
    end: u32,
    keep: bool,
    waypoint: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_remove_from_rail_base_station(
        c.c(cost),
        c.c(ret),
        c.c(error),
        DoCommandFlags::from_base(flags),
        CmdRemoveFromRailBaseStation {
            start: TileIndex::from_base(start),
            end: TileIndex::from_base(end),
            keep_rail: keep,
            waypoint,
        },
    );
}

/// `CmdBuildRoadStop`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildRoadStop {
    /// Northernmost tile of the stop.
    pub(crate) tile: TileIndex,
    /// Width of the road stop.
    pub(crate) width: u8,
    /// Length of the road stop.
    pub(crate) length: u8,
    /// Type of road stop (bus/truck).
    pub(crate) stop_type: RoadStopType,
    /// False for normal stops, true for drive-through.
    pub(crate) is_drive_through: bool,
    /// Entrance direction (`DiagDirection`) for normal stops. Converted to the axis for drive-through stops.
    pub(crate) ddir: DiagDirection,
    /// The roadtype.
    pub(crate) rt: RoadType,
    /// Road stop spec class.
    pub(crate) spec_class: RoadStopClassID,
    /// Road stop spec index.
    pub(crate) spec_index: u16,
    /// Station ID to join (`NEW_STATION` if build new one).
    pub(crate) station_to_join: StationID,
    /// Allow stations directly adjacent to other stations.
    pub(crate) adjacent: bool,
}

impl PackCommand for CmdBuildRoadStop {
    const PACKED_SIZE: usize = 17;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.width)
            .write_u8(self.length)
            .write_u8(self.stop_type.to_underlying())
            .write_bool(self.is_drive_through)
            .write_u8(self.ddir.to_underlying())
            .write_u8(self.rt.to_underlying())
            .write_u16(self.spec_class.to_underlying())
            .write_u16(self.spec_index)
            .write_u16(self.station_to_join.base())
            .write_bool(self.adjacent);
    }
}

impl Ctx<'_> {
    fn vehicle(&self) -> &crate::vehicle::VehicleServices {
        unsafe { &*self.s.vehicle }
    }
    fn stops(&self) -> &RoadStopServices {
        // SAFETY: The shared table returns a static immutable table.
        unsafe { &*(self.shared.road_stops)() }
    }
    /// `UpdateCompanyRoadInfrastructure`.
    fn update_company_road_infrastructure(&self, rt: RoadType, o: CompanyID, count: i32) {
        // SAFETY: The shared road command tables are process-lifetime.
        crate::road_cmd::update_company_road_infrastructure(
            unsafe { &*(self.shared.road_commands)() },
            rt,
            o,
            count,
        );
    }
    /// `IsRoadStationBridgeAboveOk`: test if a road station can be built below
    /// a bridge.
    fn is_road_station_bridge_above_ok(
        &self,
        out: Cost<'_>,
        tile: TileIndex,
        spec: *const RoadStopSpec,
        station_type: StationType,
        layout: StationGfx,
    ) {
        let world = crate::map_func::World::new(self.shared);
        if !world.is_bridge_above(tile) {
            return out.zero();
        }
        let rampsouth = world.get_southern_bridge_end(tile);
        let bridgeable_info = if spec.is_null() {
            (self.s.default_bridge_info)(station_type.to_underlying()).as_slice()
        } else {
            // SAFETY: The module's contract: a non-null spec is live.
            unsafe { (*spec).bridgeable_info.as_slice() }
        };
        self.is_station_bridge_above_ok(StationBridgeCheck {
            out,
            tile,
            bridgeable_info,
            station_type,
            layout,
            bridge_height: world.get_bridge_height(rampsouth),
            disallowed_msg: STR_ERROR_MUST_DEMOLISH_BRIDGE_FIRST,
        });
    }
    /// `CheckBuildAbove_Station`.
    fn check_build_above_station(&self, out: Cost<'_>, tile: TileIndex, height: i32) {
        let station_type = crate::map_func::World::new(self.shared).get_station_type(tile);
        let mut bridgeable_info =
            (self.s.default_bridge_info)(station_type.to_underlying()).as_slice();
        match station_type {
            StationType::Rail | StationType::RailWaypoint => {
                let spec = (self.s.rail_spec)(tile.base());
                if !spec.is_null() {
                    // SAFETY: The module's contract: a non-null spec is live.
                    bridgeable_info = unsafe { (*spec).bridgeable_info.as_slice() };
                }
            }
            StationType::Bus | StationType::Truck | StationType::RoadWaypoint => {
                let spec = crate::newgrf_roadstop::get_road_stop_spec(tile);
                if !spec.is_null() {
                    // SAFETY: The module's contract: a non-null spec is live.
                    bridgeable_info = unsafe { (*spec).bridgeable_info.as_slice() };
                }
            }
            _ => (),
        }
        self.is_station_bridge_above_ok(StationBridgeCheck {
            out,
            tile,
            bridgeable_info,
            station_type,
            layout: crate::map_func::World::new(self.shared).get_station_gfx(tile),
            bridge_height: height,
            disallowed_msg: StringID::INVALID_STRING_ID,
        });
    }
    /// `CheckFlatLandRoadStop`'s check of building a road+tram stop over an
    /// existing normal road tile.
    fn check_build_over_road(
        &self,
        world: &crate::map_func::World<'_>,
        cost: Cost<'_>,
        ret: Cost<'_>,
        cur_tile: TileIndex,
        rt: RoadType,
    ) {
        /* There is a road, check if we can build road+tram stop over it. */
        let road_rt = world.get_road_type(cur_tile, RoadTramType::RTT_ROAD);
        if road_rt != RoadType::INVALID_ROADTYPE {
            let road_owner = world.get_road_owner(cur_tile, RoadTramType::RTT_ROAD);
            if road_owner == CompanyID::OWNER_TOWN {
                if !(self.s.stop_on_town_road)() {
                    return cost.error(STR_ERROR_DRIVE_THROUGH_ON_TOWN_ROAD);
                }
            } else if !(self.s.stop_on_competitor_road)() && road_owner != CompanyID::OWNER_NONE {
                unsafe {
                    self.command
                        .ownership(ret.0, road_owner, TileIndex::from_base(0));
                }
                if ret.failed() {
                    return cost.take(ret);
                }
            }
            let num_pieces = world
                .get_road_bits(cur_tile, RoadTramType::RTT_ROAD)
                .to_underlying()
                .count_ones();
            if rt != RoadType::INVALID_ROADTYPE
                && road_type_is_road(rt)
                && !crate::road::has_power_on_road(self.shared, rt, road_rt)
            {
                return cost.error(STR_ERROR_NO_SUITABLE_ROAD);
            }
            if world.get_disallowed_road_directions(cur_tile) != DisallowedRoadDirections::DRD_NONE
                && road_owner != CompanyID::OWNER_TOWN
                && road_owner != CompanyID::OWNER_NONE
            {
                unsafe {
                    self.command
                        .ownership(ret.0, road_owner, TileIndex::from_base(0));
                }
                if ret.failed() {
                    return cost.take(ret);
                }
            }
            cost.add_cost(
                crate::road::road_build_cost(self.shared, road_rt)
                    .saturating_mul(i64::from(2_u32.wrapping_sub(num_pieces))),
            );
        } else if rt != RoadType::INVALID_ROADTYPE && road_type_is_road(rt) {
            cost.add_cost(crate::road::road_build_cost(self.shared, rt).saturating_mul(2));
        }
        /* There is a tram, check if we can build road+tram stop over it. */
        let tram_rt = world.get_road_type(cur_tile, RoadTramType::RTT_TRAM);
        if tram_rt != RoadType::INVALID_ROADTYPE {
            let tram_owner = world.get_road_owner(cur_tile, RoadTramType::RTT_TRAM);
            if crate::company_base::is_valid_id(self.shared, tram_owner)
                && (!(self.s.stop_on_competitor_road)()
                    /* Disallow breaking end-of-line of someone else
                     * so trams can still reverse on this tile. */
                    || world
                        .get_road_bits(cur_tile, RoadTramType::RTT_TRAM)
                        .to_underlying()
                        .is_power_of_two())
            {
                unsafe {
                    self.command
                        .ownership(ret.0, tram_owner, TileIndex::from_base(0));
                }
                if ret.failed() {
                    return cost.take(ret);
                }
            }
            let num_pieces = world
                .get_road_bits(cur_tile, RoadTramType::RTT_TRAM)
                .to_underlying()
                .count_ones();
            if rt != RoadType::INVALID_ROADTYPE
                && road_type_is_tram(rt)
                && !crate::road::has_power_on_road(self.shared, rt, tram_rt)
            {
                return cost.error(STR_ERROR_NO_SUITABLE_ROAD);
            }
            cost.add_cost(
                crate::road::road_build_cost(self.shared, tram_rt)
                    .saturating_mul(i64::from(2_u32.wrapping_sub(num_pieces))),
            );
        } else if rt != RoadType::INVALID_ROADTYPE && road_type_is_tram(rt) {
            cost.add_cost(crate::road::road_build_cost(self.shared, rt).saturating_mul(2));
        }
    }
    /// `CheckFlatLandRoadStop`: checks if a road stop can be built at the given
    /// tile.
    fn check_flat_land_road_stop(&self, context: RoadStopLandCheck<'_>) {
        let RoadStopLandCheck {
            cost,
            ret,
            cur_tile,
            allowed_z,
            spec,
            flags,
            invalid_dirs,
            is_drive_through,
            station_type,
            axis,
            station,
            rt,
        } = context;
        let world = crate::map_func::World::new(self.shared);
        self.check_buildable(
            ret,
            cur_tile,
            invalid_dirs,
            allowed_z,
            !is_drive_through,
            false,
        );
        if ret.failed() {
            return cost.take(ret);
        }
        cost.set(0);
        cost.add_cost(ret.get_cost());
        self.is_road_station_bridge_above_ok(
            ret,
            cur_tile,
            spec,
            station_type,
            StationGfx::from_base(if is_drive_through {
                GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET + axis.to_underlying()
            } else {
                find_first_bit(u64::from(invalid_dirs.base()))
            }),
        );
        if ret.failed() {
            return cost.take(ret);
        }
        /* If station is set, then we have special handling to allow building on top of already existing stations.
         * Station points to StationID::Invalid() if we can build on any station.
         * Or it points to a station if we're only allowed to build on exactly that station. */
        if world.is_tile_type(cur_tile, TileType::MP_STATION) {
            if !world.is_any_road_stop_tile(cur_tile) {
                return self.auto_clear(cost, cur_tile); // Get error message.
            }
            if station_type != world.get_station_type(cur_tile)
                || is_drive_through != world.is_drive_through_stop_tile(cur_tile)
            {
                return self.auto_clear(cost, cur_tile); // Get error message.
            }
            /* Drive-through station in the wrong direction. */
            if is_drive_through
                && world.is_drive_through_stop_tile(cur_tile)
                && world.get_drive_through_stop_axis(cur_tile) != axis
            {
                return cost.error(STR_ERROR_DRIVE_THROUGH_DIRECTION);
            }
            let st = world.get_station_index(cur_tile);
            if *station == StationID::Invalid {
                *station = st;
            } else if *station != st {
                cost.error(STR_ERROR_ADJOINS_MORE_THAN_ONE_EXISTING);
            }
            return;
        }
        let build_over_road = is_drive_through && world.is_normal_road_tile(cur_tile);
        /* Road bits in the wrong direction. */
        let rb = if world.is_normal_road_tile(cur_tile) {
            world.get_all_road_bits(cur_tile)
        } else {
            RoadBits::ROAD_NONE
        };
        let wrong = if axis == Axis::AXIS_X {
            RoadBits::ROAD_Y
        } else {
            RoadBits::ROAD_X
        };
        if build_over_road && rb & wrong != RoadBits::ROAD_NONE {
            /* Someone was pedantic and *NEEDED* three fracking different error messages. */
            return cost.error(match rb.to_underlying().count_ones() {
                1 => STR_ERROR_DRIVE_THROUGH_DIRECTION,
                2 if rb == RoadBits::ROAD_X || rb == RoadBits::ROAD_Y => {
                    STR_ERROR_DRIVE_THROUGH_DIRECTION
                }
                2 => STR_ERROR_DRIVE_THROUGH_CORNER,
                _ => STR_ERROR_DRIVE_THROUGH_JUNCTION, // 3 or 4
            });
        }
        if build_over_road {
            self.check_build_over_road(&world, cost, ret, cur_tile, rt);
        } else if rt == RoadType::INVALID_ROADTYPE {
            cost.error(STR_ERROR_THERE_IS_NO_ROAD);
        } else {
            crate::landscape_cmd::clear_command(self.command, ret.0, cur_tile, flags);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());
            cost.add_cost(crate::road::road_build_cost(self.shared, rt).saturating_mul(2));
        }
    }
    /// `CalculateRoadStopCost`: calculates cost of new road stops within the
    /// area.
    fn calculate_road_stop_cost(&self, context: RoadStopCost<'_>) {
        let RoadStopCost {
            cost,
            ret,
            tile_area,
            flags,
            is_drive_through,
            station_type,
            roadstopspec,
            axis,
            ddir,
            est,
            rt,
            unit_cost,
        } = context;
        let invalid_dirs = if is_drive_through {
            let dir = axis_to_diag_dir(axis);
            DiagDirections::from_element(dir) | DiagDirections::from_element(reverse_diag_dir(dir))
        } else {
            DiagDirections::from_element(ddir)
        };
        /* Check every tile in the area. */
        let mut allowed_z = -1;
        cost.set(0);
        for cur_tile in tile_area.tiles(self.map()) {
            // CheckFlatLandRoadStop uses both native slots; its result is left
            // in `cost`, and the accumulated amount is restored after.
            let total = cost.get_cost();
            self.check_flat_land_road_stop(RoadStopLandCheck {
                cost,
                ret,
                cur_tile,
                allowed_z: &mut allowed_z,
                spec: roadstopspec,
                flags,
                invalid_dirs,
                is_drive_through,
                station_type,
                axis,
                station: &mut *est,
                rt,
            });
            if cost.failed() {
                return;
            }
            let ret_cost = cost.get_cost();
            cost.set(total);
            let world = crate::map_func::World::new(self.shared);
            let is_preexisting_roadstop = world.is_tile_type(cur_tile, TileType::MP_STATION)
                && world.is_any_road_stop_tile(cur_tile);
            /* Only add costs if a stop doesn't already exist in the location */
            if !is_preexisting_roadstop {
                cost.add_cost(ret_cost);
                cost.add_cost(unit_cost);
            }
        }
    }
    /// `CmdBuildRoadStop`'s existing road types and owners of a tile, before any
    /// tile clearing: `INVALID_ROADTYPE` and `_current_company` where absent.
    fn existing_road_types_and_owners(
        &self,
        world: &crate::map_func::World<'_>,
        cur_tile: TileIndex,
    ) -> (RoadType, RoadType, CompanyID, CompanyID) {
        let road_rt = if world.may_have_road(cur_tile) {
            world.get_road_type(cur_tile, RoadTramType::RTT_ROAD)
        } else {
            RoadType::INVALID_ROADTYPE
        };
        let tram_rt = if world.may_have_road(cur_tile) {
            world.get_road_type(cur_tile, RoadTramType::RTT_TRAM)
        } else {
            RoadType::INVALID_ROADTYPE
        };
        let road_owner = if road_rt != RoadType::INVALID_ROADTYPE {
            world.get_road_owner(cur_tile, RoadTramType::RTT_ROAD)
        } else {
            CompanyID::from_base((self.shared.current_company)())
        };
        let tram_owner = if tram_rt != RoadType::INVALID_ROADTYPE {
            world.get_road_owner(cur_tile, RoadTramType::RTT_TRAM)
        } else {
            CompanyID::from_base((self.shared.current_company)())
        };
        (road_rt, tram_rt, road_owner, tram_owner)
    }
    /// `FindRoadStopSpot` and `*currstop = road_stop`: append `road_stop` to the
    /// station's truck or bus stop list.
    fn find_road_stop_spot_insert(
        &self,
        st: *mut BaseStation,
        truck_station: bool,
        road_stop: *mut RoadStop,
    ) {
        let primary_stop = (self.stops().head)(st, truck_station);
        if primary_stop.is_null() {
            /* we have no roadstop of the type yet, so write a "primary stop" */
            (self.s.set_stop_head)(st, truck_station, road_stop);
        } else {
            /* there are stops already, so append to the end of the list */
            let mut stop = primary_stop;
            while !next_road_stop(stop).is_null() {
                stop = next_road_stop(stop);
            }
            set_next_road_stop(stop, road_stop);
        }
    }
    /// `CmdBuildRoadStop`'s company infrastructure update on a normal road tile:
    /// remove the old bits first.
    fn remove_normal_road_infrastructure(
        &self,
        world: &crate::map_func::World<'_>,
        cur_tile: TileIndex,
        road_rt: RoadType,
        road_owner: CompanyID,
        tram_rt: RoadType,
        tram_owner: CompanyID,
    ) {
        self.update_company_road_infrastructure(
            road_rt,
            road_owner,
            -(world
                .get_road_bits(cur_tile, RoadTramType::RTT_ROAD)
                .to_underlying()
                .count_ones() as i32),
        );
        self.update_company_road_infrastructure(
            tram_rt,
            tram_owner,
            -(world
                .get_road_bits(cur_tile, RoadTramType::RTT_TRAM)
                .to_underlying()
                .count_ones() as i32),
        );
    }
    /// `CmdBuildRoadStop`'s checks of a custom road stop spec against the stop
    /// type and drive-through flag.
    fn road_stop_spec_allows(
        roadstopspec: *const RoadStopSpec,
        stop_type: RoadStopType,
        is_drive_through: bool,
    ) -> bool {
        let spec_type = read_field!(roadstopspec, stop_type);
        if stop_type == RoadStopType::Truck
            && spec_type != RoadStopAvailabilityType::ROADSTOPTYPE_FREIGHT
            && spec_type != RoadStopAvailabilityType::ROADSTOPTYPE_ALL
        {
            return false;
        }
        if stop_type == RoadStopType::Bus
            && spec_type != RoadStopAvailabilityType::ROADSTOPTYPE_PASSENGER
            && spec_type != RoadStopAvailabilityType::ROADSTOPTYPE_ALL
        {
            return false;
        }
        is_drive_through
            || !read_field!(roadstopspec, flags)
                .test(crate::newgrf_roadstop::RoadStopSpecFlag::DriveThroughOnly)
    }
    /// `CmdBuildRoadStop`: build a bus or truck stop.
    fn cmd_build_road_stop(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildRoadStop,
    ) {
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        let CmdBuildRoadStop {
            tile,
            width,
            length,
            stop_type,
            is_drive_through,
            ddir,
            rt,
            spec_class,
            spec_index,
            mut station_to_join,
            adjacent,
        } = args;
        crate::witness::hit(crate::witness::STATION_CMD_BUILD_ROAD);
        if !crate::road::val_param_road_type(self.shared, rt)
            || !is_valid_diag_direction(ddir)
            || stop_type >= RoadStopType::End
        {
            return crate::command_func::cmd_error(cost);
        }
        let reuse = station_to_join != StationID::NEW_STATION;
        if !reuse {
            station_to_join = StationID::Invalid;
        }
        let distant_join = station_to_join != StationID::Invalid;
        /* Check if the given station class is valid */
        if u32::from(spec_class.to_underlying()) >= RoadStopClass::get_class_count() {
            return crate::command_func::cmd_error(cost);
        }
        let cls = RoadStopClass::get(spec_class);
        if crate::newgrf_station::is_waypoint_class(cls.global_id()) {
            return crate::command_func::cmd_error(cost);
        }
        if u32::from(spec_index) >= cls.get_spec_count() {
            return crate::command_func::cmd_error(cost);
        }
        let roadstopspec = cls.get_spec(u32::from(spec_index));
        if !roadstopspec.is_null()
            && !Self::road_stop_spec_allows(roadstopspec, stop_type, is_drive_through)
        {
            return crate::command_func::cmd_error(cost);
        }
        /* Check if the requested road stop is too big */
        let station_spread = (self.s.spread)();
        if width > station_spread || length > station_spread {
            return cost.error(STR_ERROR_STATION_TOO_SPREAD_OUT);
        }
        /* Check for incorrect width / length. */
        if width == 0 || length == 0 {
            return crate::command_func::cmd_error(cost);
        }
        /* Check if the first tile and the last tile are valid */
        if !self.first_and_last_tile_valid(tile, u16::from(width), u16::from(length)) {
            return crate::command_func::cmd_error(cost);
        }
        let roadstop_area = TileArea {
            tile,
            w: u16::from(width),
            h: u16::from(length),
        };
        if distant_join
            && (!(self.s.distant_join)() || self.full_station(station_to_join).is_null())
        {
            return crate::command_func::cmd_error(cost);
        }
        /* Trams only have drive through stops */
        if !is_drive_through && road_type_is_tram(rt) {
            return crate::command_func::cmd_error(cost);
        }
        let axis = diag_dir_to_axis(ddir);
        self.check_if_authority_allows_new_station(cost, tile, flags);
        if cost.failed() {
            return;
        }
        let is_truck_stop = stop_type != RoadStopType::Bus;
        let station_type = if is_truck_stop {
            StationType::Truck
        } else {
            StationType::Bus
        };
        let price = if is_truck_stop {
            Price::PR_BUILD_STATION_TRUCK
        } else {
            Price::PR_BUILD_STATION_BUS
        };
        /* Total road stop cost. */
        let unit_cost = if roadstopspec.is_null() {
            crate::company::price(price)
        } else {
            crate::newgrf_roadstop::get_build_cost(roadstopspec, price)
        };
        let mut est = StationID::Invalid;
        self.calculate_road_stop_cost(RoadStopCost {
            cost,
            ret,
            tile_area: roadstop_area,
            flags,
            is_drive_through,
            station_type,
            roadstopspec,
            axis,
            ddir,
            est: &mut est,
            rt,
            unit_cost,
        });
        if cost.failed() {
            return;
        }
        // `FindJoiningRoadStop`.
        let st = self.find_joining_base_station(JoiningStation {
            out: ret,
            existing_station: est,
            station_to_join,
            adjacent,
            ta: roadstop_area,
            waypoint: false,
            road: false,
            error_message: STR_ERROR_MUST_REMOVE_ROAD_STOP_FIRST,
        });
        if ret.failed() {
            return cost.take(ret);
        }
        /* Check if this number of road stops can be allocated. */
        if !ROADSTOP_POOL.can_allocate(usize::from(roadstop_area.w) * usize::from(roadstop_area.h))
        {
            return cost.error(if is_truck_stop {
                STR_ERROR_TOO_MANY_TRUCK_STOPS
            } else {
                STR_ERROR_TOO_MANY_BUS_STOPS
            });
        }
        let st = self.build_station_part(
            ret,
            st,
            flags,
            reuse,
            roadstop_area,
            StationNaming::STATIONNAMING_ROAD,
        );
        if ret.failed() {
            return cost.take(ret);
        }
        /* Check if we can allocate a custom stationspec to this station */
        let Some(specindex) = crate::newgrf_roadstop::allocate_spec_to_road_stop(roadstopspec, st)
        else {
            return cost.error(STR_ERROR_TOO_MANY_STATION_SPECS);
        };
        /* Perform NewGRF checks */
        /* Check if the road stop is buildable */
        if !roadstopspec.is_null()
            && read_field!(roadstopspec, callback_mask)
                .test(crate::newgrf_callbacks::RoadStopCallbackMask::Avail)
        {
            let cb_res = crate::newgrf_roadstop::get_road_stop_callback(
                &crate::newgrf_roadstop::RoadStopCallbackArgs {
                    callback: CallbackID::CBID_STATION_AVAILABILITY,
                    param1: 0,
                    param2: 0,
                    roadstopspec,
                    st: std::ptr::null_mut(),
                    tile: TileIndex::INVALID_TILE,
                    roadtype: rt,
                    r#type: station_type,
                    view: 0,
                },
                crate::newgrf_spritegroup::RegisterSpan::EMPTY,
            );
            if cb_res != CALLBACK_FAILED
                && !crate::newgrf_commons::convert_8bit_boolean_callback(
                    // SAFETY: A spec's file is live while the spec is, and the original
                    // dereferences it.
                    unsafe {
                        crate::newgrf::GRFFileRef::of(
                            self.shared,
                            (*roadstopspec).grf_prop.grffile.cast(),
                        )
                    },
                    CallbackID::CBID_STATION_AVAILABILITY,
                    cb_res,
                )
            {
                return crate::command_func::cmd_error(cost);
            }
        }
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        crate::newgrf_roadstop::assign_spec_to_road_stop(roadstopspec, st, specindex);
        let world = crate::map_func::World::new(self.shared);
        /* Check every tile in the area. */
        for cur_tile in roadstop_area.tiles(self.map()) {
            /* Get existing road types and owners before any tile clearing */
            let (mut road_rt, mut tram_rt, road_owner, tram_owner) =
                self.existing_road_types_and_owners(&world, cur_tile);
            if world.is_tile_type(cur_tile, TileType::MP_STATION)
                && world.asserted(move |m| crate::station_map::is_station_road_stop(m, cur_tile))
            {
                self.remove_road_stop(ret, cur_tile, flags, i32::from(specindex));
            }
            if !roadstopspec.is_null() {
                /* Include this road stop spec's animation trigger bitmask
                 * in the station's cached copy. */
                let roadstops = crate::newgrf_roadstop::services();
                roadstops.set_cached_roadstop_anim_triggers(
                    st,
                    roadstops
                        .cached_roadstop_anim_triggers(st)
                        .with(read_field!(roadstopspec, animation.triggers)),
                );
            }
            let road_stop = RoadStop::create(self.shared, cur_tile);
            /* Insert into linked list of RoadStops. */
            self.find_road_stop_spot_insert(st, is_truck_stop, road_stop);
            self.area_add((self.s.stop_area)(st, is_truck_stop), cur_tile);
            /* Initialize an empty station. */
            crate::station_lifecycle::add_facility(
                st,
                if is_truck_stop {
                    StationFacility::TruckStop
                } else {
                    StationFacility::BusStop
                },
                cur_tile,
                unsafe { &*self.s.lifecycle },
            );
            self.before_add_tile(ret, st, cur_tile, StationRectMode::ADD_TRY);
            let owner = CompanyID::from_base((self.world().station_owner)(st));
            let index = crate::base_station_base::index(self.links().graphs, st);
            if is_drive_through {
                /* Update company infrastructure counts. If the current tile is a normal road tile, remove the old
                 * bits first. */
                if world.is_normal_road_tile(cur_tile) {
                    self.remove_normal_road_infrastructure(
                        &world, cur_tile, road_rt, road_owner, tram_rt, tram_owner,
                    );
                }
                if road_rt == RoadType::INVALID_ROADTYPE && road_type_is_road(rt) {
                    road_rt = rt;
                }
                if tram_rt == RoadType::INVALID_ROADTYPE && road_type_is_tram(rt) {
                    tram_rt = rt;
                }
                (self.s.make_drive_stop)(
                    cur_tile.base(),
                    owner.base(),
                    road_owner.base(),
                    tram_owner.base(),
                    index.base(),
                    station_type.to_underlying(),
                    road_rt.to_underlying(),
                    tram_rt.to_underlying(),
                    axis.to_underlying(),
                );
                make_drive_through(self.shared, road_stop);
            } else {
                if road_rt == RoadType::INVALID_ROADTYPE && road_type_is_road(rt) {
                    road_rt = rt;
                }
                if tram_rt == RoadType::INVALID_ROADTYPE && road_type_is_tram(rt) {
                    tram_rt = rt;
                }
                (self.s.make_bay_stop)(
                    cur_tile.base(),
                    owner.base(),
                    index.base(),
                    stop_type.to_underlying(),
                    road_rt.to_underlying(),
                    tram_rt.to_underlying(),
                    ddir.to_underlying(),
                );
            }
            self.update_company_road_infrastructure(
                road_rt,
                road_owner,
                ROAD_STOP_TRACKBIT_FACTOR as i32,
            );
            self.update_company_road_infrastructure(
                tram_rt,
                tram_owner,
                ROAD_STOP_TRACKBIT_FACTOR as i32,
            );
            unsafe {
                CompanyInfrastructure::add_station(
                    {
                        if infrastructure_ptr.is_null() {
                            infrastructure_ptr = CompanyInfrastructure::get(self.shared, owner);
                        }
                        infrastructure_ptr
                    },
                    1,
                );
            };
            (self.s.set_custom_road_index)(cur_tile.base(), specindex);
            if !roadstopspec.is_null() {
                (crate::newgrf_roadstop::services().set_road_stop_random_bits)(
                    st,
                    cur_tile.base(),
                    gb((self.shared.random)(self.shared.context), 0, 8) as u8,
                );
                crate::newgrf_roadstop::trigger_road_stop_animation(
                    st,
                    cur_tile,
                    crate::station_type::StationAnimationTrigger::Built,
                    crate::cargo_type::CargoType::INVALID_CARGO,
                );
            }
            (self.shared.mark_dirty)(cur_tile.base());
        }
        if !st.is_null() {
            self.after_station_tile_set_change(st, true, station_type);
        }
    }
    /// `RemoveRoadStop`: remove a bus station/truck stop. A negative
    /// `replacement_spec_index` means the tile is not being replaced.
    fn remove_road_stop(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        replacement_spec_index: i32,
    ) {
        crate::witness::hit(crate::witness::STATION_CMD_REMOVE_ROAD_TILE);
        let world = crate::map_func::World::new(self.shared);
        let st = self.full_station(world.get_station_index(tile));
        if CompanyID::from_base((self.shared.current_company)()) != CompanyID::OWNER_WATER {
            unsafe {
                self.command.ownership(
                    cost.0,
                    CompanyID::from_base((self.world().station_owner)(st)),
                    TileIndex::from_base(0),
                );
            }
            if cost.failed() {
                return;
            }
        }
        let is_truck = world.asserted(move |m| crate::station_map::is_truck_stop(m, tile));
        let cur_stop = road_stop_by_tile(
            self.shared,
            tile,
            if is_truck {
                RoadStopType::Truck
            } else {
                RoadStopType::Bus
            },
        );
        /* don't do the check for drive-through road stops when company bankrupts */
        if world.is_drive_through_stop_tile(tile) && flags.test(DoCommandFlag::Bankrupt) {
            /* remove the 'going through road stop' status from all vehicles on that tile */
            if flags.test(DoCommandFlag::Execute) {
                crate::vehicle_func::vehicles_on_tile(self.map(), tile, |v| {
                    if v.r#type() != VehicleType::VEH_ROAD {
                        return;
                    }
                    /* Okay... we are a road vehicle on a drive through road stop.
                     * But that road stop has just been removed, so we need to make
                     * sure we are in a valid state... however, vehicles can also
                     * turn on road stop tiles, so only clear the 'road stop' state
                     * bits and only when the state was 'in road stop', otherwise
                     * we'll end up clearing the turn around bits. */
                    let rv = (self.s.road_vehicle_owner)(v);
                    // SAFETY: Live road owner; no borrow crosses this access.
                    unsafe { crate::road::clear_removed_drive_stop(rv) };
                });
            }
        } else {
            self.command.no_vehicle(cost.0, tile);
            if cost.failed() {
                return;
            }
        }
        let spec = crate::newgrf_roadstop::get_road_stop_spec(tile);
        if flags.test(DoCommandFlag::Execute) {
            let primary_stop = (self.stops().head)(st, is_truck);
            let next = next_road_stop(cur_stop);
            if primary_stop == cur_stop {
                /* removed the first stop in the list */
                (self.s.set_stop_head)(st, is_truck, next);
                /* removed the only stop? */
                if next.is_null() {
                    (self.s.reset_facilities)(
                        st,
                        StationFacilities::from_element(if is_truck {
                            StationFacility::TruckStop
                        } else {
                            StationFacility::BusStop
                        })
                        .base(),
                    );
                    (self.s.orders_dirty)();
                }
            } else {
                /* tell the predecessor in the list to skip this stop */
                let mut pred = primary_stop;
                while next_road_stop(pred) != cur_stop {
                    pred = next_road_stop(pred);
                }
                set_next_road_stop(pred, next);
            }
            /* Update company infrastructure counts. */
            for rtt in [RoadTramType::RTT_ROAD, RoadTramType::RTT_TRAM] {
                let rt = world.get_road_type(tile, rtt);
                self.update_company_road_infrastructure(
                    rt,
                    world.get_road_owner(tile, rtt),
                    -(ROAD_STOP_TRACKBIT_FACTOR as i32),
                );
            }
            let owner = CompanyID::from_base((self.world().station_owner)(st));
            unsafe {
                CompanyInfrastructure::add_station(
                    CompanyInfrastructure::get(self.shared, owner),
                    u32::MAX,
                );
            };
            (self.command.infrastructure_dirty)(owner.base());
            let specindex = crate::station_map::get_custom_road_stop_spec_index(self.s, tile);
            (self.s.close_stop_inspect)(tile.base());
            if world.is_drive_through_stop_tile(tile) {
                /* Clears the tile for us */
                clear_drive_through(self.shared, cur_stop);
                crate::animated_tile::delete_animated_tile(tile, false);
            } else {
                crate::ground::do_clear_square(tile, self.shared);
            }
            // SAFETY: The live stop, which the station's list no longer holds.
            unsafe { RoadStop::delete(cur_stop) };
            /* Make sure no vehicle is going to the old roadstop. Narrow the search to any road vehicles with an order to
             * this station, then look for any currently heading to the tile. */
            let station_id = crate::base_station_base::index(self.links().graphs, st);
            crate::vehiclelist_func::find_vehicles_with_order(
                self.links(),
                |v| v.r#type() == VehicleType::VEH_ROAD,
                |order| {
                    order.is_type(OrderType::OT_GOTO_STATION)
                        && order.get_destination() == station_id
                },
                |v| {
                    if v.current_order().get_type() == OrderType::OT_GOTO_STATION
                        && v.dest_tile() == tile
                    {
                        let destination = (self.s.order_station_location)(v, station_id.base());
                        crate::road::set_road_dest_tile(v, TileIndex::from_base(destination));
                    }
                },
            );
            self.after_remove_tile(st, tile);
            if replacement_spec_index < 0 {
                self.after_station_tile_set_change(
                    st,
                    false,
                    if is_truck {
                        StationType::Truck
                    } else {
                        StationType::Bus
                    },
                );
            }
            (self.s.remove_stop_tile_data)(st, tile.base());
            if specindex as i32 != replacement_spec_index {
                crate::newgrf_roadstop::deallocate_spec_from_road_stop(st, specindex as u8);
            }
            /* Update the tile area of the truck/bus stop */
            (self.s.clear_stop_area)(st, is_truck);
            let mut rs = (self.stops().head)(st, is_truck);
            while !rs.is_null() {
                self.area_add((self.s.stop_area)(st, is_truck), road_stop_xy(rs));
                rs = next_road_stop(rs);
            }
        }
        let category = if is_truck {
            Price::PR_CLEAR_STATION_TRUCK
        } else {
            Price::PR_CLEAR_STATION_BUS
        };
        cost.set(if spec.is_null() {
            crate::company::price(category)
        } else {
            crate::newgrf_roadstop::get_clear_cost(spec, category)
        });
    }
    /// `RemoveRoadWaypointStop`: remove a road waypoint. A negative
    /// `replacement_spec_index` means the tile is not being replaced.
    fn remove_road_waypoint_stop(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        replacement_spec_index: i32,
    ) {
        let road_world = crate::map_func::World::new(self.shared);
        crate::witness::hit(crate::witness::STATION_CMD_REMOVE_ROAD_TILE);
        let wp = self.waypoint(road_world.get_station_index(tile));
        if CompanyID::from_base((self.shared.current_company)()) != CompanyID::OWNER_WATER {
            unsafe {
                self.command.ownership(
                    cost.0,
                    CompanyID::from_base((self.world().station_owner)(wp)),
                    TileIndex::from_base(0),
                );
            }
            if cost.failed() {
                return;
            }
        }
        /* Ignore vehicles when the company goes bankrupt. The road will remain, any vehicles going to the waypoint will be removed. */
        if !flags.test(DoCommandFlag::Bankrupt) {
            self.command.no_vehicle(cost.0, tile);
            if cost.failed() {
                return;
            }
        }
        let spec = crate::newgrf_roadstop::get_road_stop_spec(tile);
        if flags.test(DoCommandFlag::Execute) {
            /* Update company infrastructure counts. */
            for rtt in [RoadTramType::RTT_ROAD, RoadTramType::RTT_TRAM] {
                let rt = road_world.get_road_type(tile, rtt);
                self.update_company_road_infrastructure(
                    rt,
                    road_world.get_road_owner(tile, rtt),
                    -(ROAD_STOP_TRACKBIT_FACTOR as i32),
                );
            }
            let owner = CompanyID::from_base((self.world().station_owner)(wp));
            unsafe {
                CompanyInfrastructure::add_station(
                    CompanyInfrastructure::get(self.shared, owner),
                    u32::MAX,
                );
            };
            (self.command.infrastructure_dirty)(owner.base());
            let specindex = crate::station_map::get_custom_road_stop_spec_index(self.s, tile);
            (self.s.close_stop_inspect)(tile.base());
            crate::ground::do_clear_square(tile, self.shared);
            self.after_remove_tile(wp, tile);
            (self.s.remove_stop_tile_data)(wp, tile.base());
            if specindex as i32 != replacement_spec_index {
                crate::newgrf_roadstop::deallocate_spec_from_road_stop(wp, specindex as u8);
            }
            if replacement_spec_index < 0 {
                // `MakeRoadWaypointStationAreaSmaller`.
                let road_waypoint_area = self.make_station_area_smaller(
                    Self::area((self.s.road_waypoint_tile_area)(wp)),
                    |tile| self.tile_belongs_to_road_waypoint_station(wp, tile),
                );
                (self.s.set_road_waypoint_area)(wp, road_waypoint_area);
                self.update_station_sign_coord(wp);
                /* if we deleted the whole waypoint, delete the road facility. */
                if road_waypoint_area.tile == TileIndex::INVALID_TILE {
                    (self.s.reset_facilities)(
                        wp,
                        (StationFacilities::from_element(StationFacility::BusStop)
                            | StationFacilities::from_element(StationFacility::TruckStop))
                        .base(),
                    );
                    (self.s.facility_widget)(wp, StationType::Bus.to_underlying());
                    (self.s.virtual_coord)(wp);
                    self.delete_station_if_empty(wp);
                }
            }
        }
        cost.set(if spec.is_null() {
            crate::company::price(Price::PR_CLEAR_STATION_TRUCK)
        } else {
            crate::newgrf_roadstop::get_clear_cost(spec, Price::PR_CLEAR_STATION_TRUCK)
        });
    }
    /// `RemoveGenericRoadStop`: remove a tile area of road stop or road
    /// waypoints.
    fn remove_generic_road_stop(&self, context: RoadStopRemoval<'_>) {
        // `road_type[RTT_ROAD]`, `road_type[RTT_TRAM]` and the owner pair.
        const RTT_ROAD: usize = RoadTramType::RTT_ROAD.to_underlying() as usize;
        const RTT_TRAM: usize = RoadTramType::RTT_TRAM.to_underlying() as usize;
        let RoadStopRemoval {
            cost,
            ret,
            last_error,
            flags,
            roadstop_area,
            road_waypoint,
            remove_road,
        } = context;
        let world = crate::map_func::World::new(self.shared);
        cost.set(0);
        last_error.error(STR_ERROR_THERE_IS_NO_STATION);
        let mut had_success = false;
        for cur_tile in roadstop_area.tiles(self.map()) {
            /* Make sure the specified tile is a road stop of the correct type */
            if !world.is_tile_type(cur_tile, TileType::MP_STATION)
                || !world.is_any_road_stop_tile(cur_tile)
                || world.asserted(move |m| crate::station_map::is_road_waypoint(m, cur_tile))
                    != road_waypoint
            {
                continue;
            }
            /* Save information on to-be-restored roads before the stop is removed. */
            let mut road_bits = RoadBits::ROAD_NONE;
            let mut road_type = [RoadType::INVALID_ROADTYPE; 2];
            let mut road_owner = [CompanyID::OWNER_NONE; 2];
            if world.is_drive_through_stop_tile(cur_tile) {
                for rtt in [RoadTramType::RTT_ROAD, RoadTramType::RTT_TRAM] {
                    let i = usize::from(rtt.to_underlying());
                    road_type[i] = world.get_road_type(cur_tile, rtt);
                    if road_type[i] == RoadType::INVALID_ROADTYPE {
                        continue;
                    }
                    road_owner[i] = world.get_road_owner(cur_tile, rtt);
                    /* If we don't want to preserve our roads then restore only roads of others. */
                    if remove_road
                        && road_owner[i] == CompanyID::from_base((self.shared.current_company)())
                    {
                        road_type[i] = RoadType::INVALID_ROADTYPE;
                    }
                }
                road_bits = crate::road_func::axis_to_road_bits(
                    world.get_drive_through_stop_axis(cur_tile),
                );
            }
            if road_waypoint {
                self.remove_road_waypoint_stop(ret, cur_tile, flags, -1);
            } else {
                self.remove_road_stop(ret, cur_tile, flags, -1);
            }
            if ret.failed() {
                last_error.take(ret);
                continue;
            }
            cost.add_cost(ret.get_cost());
            had_success = true;
            /* Restore roads. */
            if flags.test(DoCommandFlag::Execute)
                && (road_type[RTT_ROAD] != RoadType::INVALID_ROADTYPE
                    || road_type[RTT_TRAM] != RoadType::INVALID_ROADTYPE)
            {
                let town =
                    crate::town::spatial::closest_town_from_tile(self.shared, cur_tile, u32::MAX);
                let authority = unsafe { &*self.s.authority };
                let town = authority.index(town).base();
                (self.rail().make_road)(
                    cur_tile.base(),
                    crate::rail_cmd::CrossingRoad {
                        bits: road_bits,
                        road_type: road_type[RTT_ROAD],
                        tram_type: road_type[RTT_TRAM],
                        town,
                        road_owner: road_owner[RTT_ROAD].base(),
                        tram_owner: road_owner[RTT_TRAM].base(),
                    },
                );
                /* Update company infrastructure counts. */
                let count = road_bits.to_underlying().count_ones() as i32;
                self.update_company_road_infrastructure(
                    road_type[RTT_ROAD],
                    road_owner[RTT_ROAD],
                    count,
                );
                self.update_company_road_infrastructure(
                    road_type[RTT_TRAM],
                    road_owner[RTT_TRAM],
                    count,
                );
            }
        }
        if !had_success {
            cost.take(last_error);
        }
    }
    /// `CmdRemoveRoadStop`: remove bus or truck stops.
    fn cmd_remove_road_stop(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdRemoveRoadStop,
    ) {
        let CmdRemoveRoadStop {
            tile,
            width,
            height,
            stop_type,
            remove_road,
        } = args;
        if stop_type >= RoadStopType::End {
            return crate::command_func::cmd_error(cost);
        }
        /* Check for incorrect width / height. */
        if width == 0 || height == 0 {
            return crate::command_func::cmd_error(cost);
        }
        /* Check if the first tile and the last tile are valid */
        if !self.first_and_last_tile_valid(tile, u16::from(width), u16::from(height)) {
            return crate::command_func::cmd_error(cost);
        }
        /* Bankrupting company is not supposed to remove roads, there may be road vehicles. */
        if remove_road && flags.test(DoCommandFlag::Bankrupt) {
            return crate::command_func::cmd_error(cost);
        }
        let roadstop_area = TileArea {
            tile,
            w: u16::from(width),
            h: u16::from(height),
        };
        self.remove_generic_road_stop(RoadStopRemoval {
            cost,
            ret,
            last_error: error,
            flags,
            roadstop_area,
            road_waypoint: false,
            remove_road,
        });
    }
    /// `CmdRemoveFromRoadWaypoint`: remove road waypoints.
    fn cmd_remove_from_road_waypoint(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdRemoveFromRoadWaypoint,
    ) {
        let CmdRemoveFromRoadWaypoint { start, mut end } = args;
        if end == 0 {
            end = start;
        }
        let map_size = self.shared.map_size();
        if start >= map_size || end >= map_size {
            return crate::command_func::cmd_error(cost);
        }
        let roadstop_area = TileArea::from_corners(self.map(), map_size, start, end);
        self.remove_generic_road_stop(RoadStopRemoval {
            cost,
            ret,
            last_error: error,
            flags,
            roadstop_area,
            road_waypoint: true,
            remove_road: false,
        });
    }
}

/// `CmdRemoveRoadStop`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveRoadStop {
    /// Northernmost tile of the removal area.
    pub(crate) tile: TileIndex,
    /// Width of the removal area.
    pub(crate) width: u8,
    /// Height of the removal area.
    pub(crate) height: u8,
    /// Type of stop (bus/truck).
    pub(crate) stop_type: RoadStopType,
    /// Remove roads of drive-through stops?
    pub(crate) remove_road: bool,
}

impl PackCommand for CmdRemoveRoadStop {
    const PACKED_SIZE: usize = 8;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.width)
            .write_u8(self.height)
            .write_u8(self.stop_type.to_underlying())
            .write_bool(self.remove_road);
    }
}
/// `CmdRemoveFromRoadWaypoint`'s arguments.
#[derive(Clone, Copy)]
struct CmdRemoveFromRoadWaypoint {
    /// Tile of road waypoint piece to remove.
    start: TileIndex,
    /// Other edge of the rect to remove.
    end: TileIndex,
}

/// # Safety
/// Tables, native cost slots and serialized map/pools remain live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_build_road(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    width: u8,
    length: u8,
    stop_type: u8,
    drive: bool,
    dir: u8,
    rt: u8,
    class: u16,
    index: u16,
    target: u16,
    adjacent: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_road_stop(
        c.c(cost),
        c.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildRoadStop {
            tile: TileIndex::from_base(tile),
            width,
            length,
            stop_type: RoadStopType::from_underlying(stop_type),
            is_drive_through: drive,
            ddir: DiagDirection::from_underlying(dir),
            rt: RoadType::from_underlying(rt),
            spec_class: RoadStopClassID::from_underlying(class),
            spec_index: index,
            station_to_join: StationID::from_base(target),
            adjacent,
        },
    );
}

/// `CmdRemoveRoadStop`, for the native facade.
/// # Safety
/// Tables and three native cost slots are live for the serialized synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_remove_road_stop(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    error: *mut CommandCost,
    flags: u16,
    tile: u32,
    width: u8,
    height: u8,
    stop_type: u8,
    remove_road: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_remove_road_stop(
        c.c(cost),
        c.c(ret),
        c.c(error),
        DoCommandFlags::from_base(flags),
        CmdRemoveRoadStop {
            tile: TileIndex::from_base(tile),
            width,
            height,
            stop_type: RoadStopType::from_underlying(stop_type),
            remove_road,
        },
    );
}

/// `CmdRemoveFromRoadWaypoint`, for the native facade.
/// # Safety
/// Tables and three native cost slots are live for the serialized synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_remove_from_road_waypoint(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    error: *mut CommandCost,
    flags: u16,
    start: u32,
    end: u32,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_remove_from_road_waypoint(
        c.c(cost),
        c.c(ret),
        c.c(error),
        DoCommandFlags::from_base(flags),
        CmdRemoveFromRoadWaypoint {
            start: TileIndex::from_base(start),
            end: TileIndex::from_base(end),
        },
    );
}

/// `CmdBuildAirport`'s arguments.
#[derive(Clone, Copy)]
struct CmdBuildAirport {
    /// Tile where airport will be built.
    tile: TileIndex,
    /// Airport type, @see airport.h.
    airport_type: u8,
    /// Airport layout.
    layout: u8,
    /// Station ID to join (`NEW_STATION` if build new one).
    station_to_join: StationID,
    /// Allow airports directly adjacent to other airports.
    allow_adjacent: bool,
}

impl Ctx<'_> {
    /// `AirportTileTableIterator` over `spec->layouts[layout].tiles` from `tile`: each entry's
    /// tile is the base tile plus `ToTileIndexDiff(ti)`. The layout's elements are read one at
    /// a time through their address, which stays valid: a spec changes only while GRFs load.
    fn airport_tiles(
        &self,
        spec: *const AirportSpec,
        layout: u8,
        tile: TileIndex,
    ) -> impl Iterator<Item = AirportTile> + '_ {
        let map = self.map();
        // SAFETY: A slot of the static array, whose layout the caller checked; the vector's
        // header is read, not borrowed.
        let (data, len) = unsafe {
            let layouts = &(*spec).layouts;
            let layout = &layouts[usize::from(layout)];
            (layout.tiles.as_mut_ptr().cast_const(), layout.tiles.len())
        };
        (0..len).map(move |index| {
            let att = data.wrapping_add(index);
            // SAFETY: An element of the layout; `GetStationGfx` and the offset are read in
            // place, field by field.
            let (ti, gfx) = unsafe {
                (
                    (&raw const (*att).ti).read(),
                    (&raw const (*att).gfx).read(),
                )
            };
            AirportTile {
                tile: tile + map.to_tile_index_diff(ti),
                gfx,
            }
        })
    }
    /// `AirportGetNearestTown`: finds the town nearest to given airport. Based
    /// on minimal manhattan distance to any airport's tile. If two towns have
    /// the same distance, town with lower index is returned. Returns the town
    /// and `mindist`.
    fn airport_get_nearest_town(
        &self,
        spec: *const AirportSpec,
        rotation: Direction,
        tile: TileIndex,
        it: impl Iterator<Item = TileIndex>,
    ) -> (*const crate::town_type::TownHandle, u32) {
        let world = crate::map_func::World::new(self.shared);
        native_assert!(world.assertions() => (self.shared.town_count)() > 0);

        let map = self.map();
        let mut nearest = std::ptr::null();
        // SAFETY: A slot of the static array or the dummy constant; field-sized loads.
        let (size_x, size_y) = unsafe { ((*spec).size_x, (*spec).size_y) };
        let (width, height) = if rotation == Direction::DIR_E || rotation == Direction::DIR_W {
            (size_y, size_x)
        } else {
            (size_x, size_y)
        };
        let perimeter_min_x = map.tile_x(tile);
        let perimeter_min_y = map.tile_y(tile);
        let perimeter_max_x = perimeter_min_x + u32::from(width) - 1;
        let perimeter_max_y = perimeter_min_y + u32::from(height) - 1;
        let mut mindist = u32::MAX - 1; // prevent overflow
        let authority = unsafe { &*self.s.authority };
        for cur_tile in it {
            native_assert!(world.assertions() => crate::math::is_inside_bs(
                map.tile_x(cur_tile) as usize,
                perimeter_min_x as usize,
                usize::from(width),
            ));
            native_assert!(world.assertions() => crate::math::is_inside_bs(
                map.tile_y(cur_tile) as usize,
                perimeter_min_y as usize,
                usize::from(height),
            ));
            let (x, y) = (map.tile_x(cur_tile), map.tile_y(cur_tile));
            if x != perimeter_min_x
                && x != perimeter_max_x
                && y != perimeter_min_y
                && y != perimeter_max_y
            {
                continue;
            }
            let t = crate::town::spatial::calc_closest_town_from_tile(
                self.shared,
                cur_tile,
                mindist.wrapping_add(1),
            );
            if t.is_null() {
                continue;
            }
            let xy = unsafe { crate::town::position((self.shared.town_owner)(t)) }.base();
            let dist = map.distance_manhattan(TileIndex::from_base(xy), cur_tile);
            if dist == mindist && authority.index(t) < authority.index(nearest) {
                nearest = t;
            }
            if dist < mindist {
                nearest = t;
                mindist = dist;
            }
        }
        (nearest, mindist)
    }
    /// `AirportGetNearestTown(const Station *st, uint &mindist)`: finds the
    /// town nearest to given existing airport.
    fn airport_get_nearest_town_of(
        &self,
        world: &crate::map_func::World<'_>,
        st: *mut BaseStation,
    ) -> (*const crate::town_type::TownHandle, u32) {
        let airport = self.s.airport(st);
        let rotation = Direction::from_underlying((self.s.airport_rotation)(st));
        let id = crate::base_station_base::index(self.links().graphs, st);
        // `AirportTileIterator(st)`: the airport area's tiles that belong to it.
        self.airport_get_nearest_town(
            crate::station_base::station_airport_get_spec(st, unsafe { &*self.s.airport_runtime }),
            rotation,
            airport.tile,
            airport
                .tiles(world.dimensions)
                .filter(|&t| crate::station_base::tile_belongs_to_airport(world, id, t)),
        )
    }
    /// `GetAirportNoiseLevelForDistance`: get a possible noise reduction factor
    /// based on distance from town center. The further you get, the less noise
    /// you generate.
    fn get_airport_noise_level_for_distance(&self, spec: *const AirportSpec, distance: u32) -> u8 {
        // SAFETY: A slot of the static array or the dummy constant; a field-sized load.
        let noise_level = unsafe { (*spec).noise_level };
        /* 0 cannot be accounted, and 1 is the lowest that can be reduced from town.
         * So no need to go any further*/
        if noise_level < 2 {
            return noise_level;
        }
        /* The steps for measuring noise reduction are based on the "magical" (and arbitrary) 8 base distance
         * adding the town_council_tolerance 4 times, as a way to graduate, depending of the tolerance.
         * Basically, it says that the less tolerant a town is, the bigger the distance before
         * an actual decrease can be granted */
        let town_tolerance_distance = 8_u8.wrapping_add(
            crate::town::council_tolerance(unsafe { &*self.s.shared }).wrapping_mul(4),
        );
        /* now, we want to have the distance segmented using the distance judged bareable by town
         * This will give us the coefficient of reduction the distance provides. */
        let noise_reduction = distance / u32::from(town_tolerance_distance);
        /* If the noise reduction equals the airport noise itself, don't give it for free.
         * Otherwise, simply reduce the airport's level. */
        if noise_reduction >= u32::from(noise_level) {
            1
        } else {
            (u32::from(noise_level) - noise_reduction) as u8
        }
    }
    /// `UpdateAirportsNoise`: recalculate the noise generated by the airports
    /// of each town.
    fn update_airports_noise(&self) {
        let mut from = 0;
        loop {
            let id = (self.shared.town_next_id)(from);
            if id == u32::MAX {
                break;
            }
            from = id + 1;
            let owner = (self.shared.town_owner_by_id)(id);
            let fields = crate::town::simulation(owner);
            unsafe {
                (&raw mut (*fields).noise_reached).write(0);
            }
        }
        for id in 0..(self.world().pool_size)() {
            let st = self.full_station(StationID::from_base(id as u16));
            if st.is_null() {
                continue;
            }
            if TileIndex::from_base((self.s.airport_tile)(st)) != TileIndex::INVALID_TILE
                && (self.s.airport_type)(st) != AirportTypes::AT_OILRIG.to_underlying()
            {
                let (nearest, dist) =
                    self.airport_get_nearest_town_of(&crate::map_func::World::new(self.shared), st);
                let spec = crate::station_base::station_airport_get_spec(st, unsafe {
                    &*self.s.airport_runtime
                });
                let noise = self.get_airport_noise_level_for_distance(spec, dist);
                let noise_reached = self.noise_reached(nearest);
                unsafe {
                    noise_reached.write(noise_reached.read().wrapping_add(u16::from(noise)));
                }
            }
        }
    }
    /// `t->noise_reached`, for immediate access only.
    fn noise_reached(&self, t: *const crate::town_type::TownHandle) -> *mut u16 {
        let owner = (self.shared.town_owner)(t);
        let fields = crate::town::simulation(owner);
        unsafe { &raw mut (*fields).noise_reached }
    }
    /// `CmdBuildAirport`'s check whether the local authority would allow a new
    /// airport; `STR_NULL` when it would, otherwise the refusal and its town.
    fn check_local_authority_allows_airport(
        &self,
        tile: TileIndex,
        nearest: *const crate::town_type::TownHandle,
        newnoise_level: u32,
    ) -> (StringID, *const crate::town_type::TownHandle) {
        let mut authority_refuse_message = STR_NULL;
        let mut authority_refuse_town = std::ptr::null();
        if unsafe { (*self.s.shared).settings() }.station_noise_level() {
            /* do not allow to build a new airport if this raise the town noise over the maximum allowed by town */
            // `nearest` is read only with the setting on: with no towns the original
            // returns the estimate without dereferencing it.
            let noise_reached = self.noise_reached(nearest);
            if u32::from(unsafe { noise_reached.read() }) + newnoise_level
                > u32::from((self.s.town_max_noise)(nearest))
            {
                authority_refuse_message = STR_ERROR_LOCAL_AUTHORITY_REFUSES_NOISE;
                authority_refuse_town = nearest;
            }
        } else if TownCouncilAttitudes::from_underlying(crate::town::council_tolerance(unsafe {
            &*self.s.shared
        })) != TownCouncilAttitudes::TOWN_COUNCIL_PERMISSIVE
        {
            let t = crate::town::spatial::closest_town_from_tile(self.shared, tile, u32::MAX);
            let mut num = 0_u32;
            for id in 0..(self.world().pool_size)() {
                let st = self.full_station(StationID::from_base(id as u16));
                if st.is_null() {
                    continue;
                }
                if (self.s.station_town)(st) == t
                    && StationFacilities::from_base((self.world().facilities)(st))
                        .test(StationFacility::Airport)
                    && (self.s.airport_type)(st) != AirportTypes::AT_OILRIG.to_underlying()
                {
                    num += 1;
                }
            }
            if num >= 2 {
                authority_refuse_message = STR_ERROR_LOCAL_AUTHORITY_REFUSES_AIRPORT;
                authority_refuse_town = t;
            }
        }
        (authority_refuse_message, authority_refuse_town)
    }
    /// `CmdBuildAirport`'s execution over the layout's tiles: make each
    /// airport tile, then trigger the built animation.
    fn make_airport_tiles(
        &self,
        st: *mut BaseStation,
        spec: *const AirportSpec,
        layout: u8,
        tile: TileIndex,
        (owner, index): (CompanyID, StationID),
    ) {
        for iter in self.airport_tiles(spec, layout, tile) {
            (self.s.make_airport)(
                iter.tile.base(),
                owner.base(),
                index.base(),
                iter.gfx.base(),
                crate::water_map::WaterClass::Invalid.to_underlying(),
            );
            (self.s.set_random_bits)(
                iter.tile.base(),
                gb((self.shared.random)(self.shared.context), 0, 4) as u8,
            );
            self.area_add(self.s.airport_area_of(st), iter.tile);
            let ats = crate::newgrf_airport::airport_tile_spec_get_translated(iter.gfx);
            // SAFETY: A slot of the static array; a field-sized load.
            if unsafe { (*ats).animation.status } != AnimationStatus::NoAnimation {
                crate::animated_tile::add_animated_tile(iter.tile, true);
            }
        }
        /* Only call the animation trigger after all tiles have been built */
        for iter in self.airport_tiles(spec, layout, tile) {
            crate::newgrf_airport::trigger_airport_tile_animation(
                (crate::newgrf_station::stations(self.shared).as_station)(st),
                iter.tile,
                AirportAnimationTrigger::Built,
            );
        }
    }
    /// `CmdBuildAirport`: place an Airport.
    fn cmd_build_airport(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildAirport,
    ) {
        let CmdBuildAirport {
            tile,
            airport_type,
            layout,
            mut station_to_join,
            allow_adjacent,
        } = args;
        crate::witness::hit(crate::witness::STATION_CMD_BUILD_AIRPORT);
        let reuse = station_to_join != StationID::NEW_STATION;
        if !reuse {
            station_to_join = StationID::Invalid;
        }
        let distant_join = station_to_join != StationID::Invalid;
        if distant_join
            && (!(self.s.distant_join)() || self.full_station(station_to_join).is_null())
        {
            return crate::command_func::cmd_error(cost);
        }
        if airport_type >= AirportTypes::NUM_AIRPORTS.to_underlying() {
            return crate::command_func::cmd_error(cost);
        }
        self.check_if_authority_allows_new_station(cost, tile, flags);
        if cost.failed() {
            return;
        }
        /* Check if a valid, buildable airport was chosen for construction */
        let runtime = unsafe { &*self.s.airport_runtime };
        let spec = AirportSpec::get(airport_type).cast_const();
        // SAFETY: A slot of the static array; the reads below are field-sized loads, and the
        // two methods read the slot alone.
        unsafe {
            if !AirportSpec::is_available(spec, runtime)
                || usize::from(layout) >= (*spec).layouts.len()
                || !AirportSpec::is_within_map_bounds(spec, layout, tile, runtime)
            {
                return crate::command_func::cmd_error(cost);
            }
        }
        // SAFETY: As above.
        let (rotation, size_x, size_y) = unsafe {
            (
                (&(*spec).layouts)[usize::from(layout)].rotation,
                (*spec).size_x,
                (*spec).size_y,
            )
        };
        let (w, h) = if rotation == Direction::DIR_E || rotation == Direction::DIR_W {
            (size_y, size_x)
        } else {
            (size_x, size_y)
        };
        let airport_area = TileArea {
            tile,
            w: u16::from(w),
            h: u16::from(h),
        };
        let station_spread = (self.s.spread)();
        if w > station_spread || h > station_spread {
            return cost.error(STR_ERROR_STATION_TOO_SPREAD_OUT);
        }
        // `CheckFlatLandAirport`: checks if an airport can be built at the
        // given location and clear the area.
        let mut allowed_z = -1;
        cost.set(0);
        for tile_iter in self.airport_tiles(spec, layout, tile) {
            self.check_buildable(
                ret,
                tile_iter.tile,
                DiagDirections::EMPTY,
                &mut allowed_z,
                true,
                true,
            );
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());
            crate::landscape_cmd::clear_command(self.command, ret.0, tile_iter.tile, flags);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(ret.get_cost());
        }
        /* The noise level is the noise from the airport and reduce it to account for the distance to the town center. */
        let (nearest, dist) = self.airport_get_nearest_town(
            spec,
            rotation,
            tile,
            self.airport_tiles(spec, layout, tile).map(|t| t.tile),
        );
        let newnoise_level = u32::from(self.get_airport_noise_level_for_distance(spec, dist));
        let authority = unsafe { &*self.s.authority };
        /* Check if local auth would allow a new airport */
        let (authority_refuse_message, authority_refuse_town) =
            self.check_local_authority_allows_airport(tile, nearest, newnoise_level);
        if authority_refuse_message != STR_NULL {
            (self.cost.error_param)(
                cost.0,
                authority_refuse_message.base(),
                u64::from(authority.index(authority_refuse_town).base()),
            );
            return;
        }
        let mut st = self.find_joining_base_station(JoiningStation {
            out: ret,
            existing_station: StationID::Invalid,
            station_to_join,
            adjacent: allow_adjacent,
            ta: airport_area,
            waypoint: false,
            road: false,
            error_message: STR_ERROR_MUST_REMOVE_RAILWAY_STATION_FIRST,
        });
        if ret.failed() {
            return cost.take(ret);
        }
        /* Distant join */
        if st.is_null() && distant_join {
            st = self.full_station(station_to_join);
        }
        let name_class =
            if (self.s.airport_airplanes)(crate::airport::get_airport(airport_type, unsafe {
                &*self.s.airport_runtime
            })) {
                StationNaming::STATIONNAMING_AIRPORT
            } else {
                StationNaming::STATIONNAMING_HELIPORT
            };
        st = self.build_station_part(ret, st, flags, reuse, airport_area, name_class);
        if ret.failed() {
            return cost.take(ret);
        }
        if !st.is_null()
            && TileIndex::from_base((self.s.airport_tile)(st)) != TileIndex::INVALID_TILE
        {
            return cost.error(STR_ERROR_TOO_CLOSE_TO_ANOTHER_AIRPORT);
        }
        for _ in self.airport_tiles(spec, layout, tile) {
            cost.add_cost(crate::company::price(Price::PR_BUILD_STATION_AIRPORT));
        }
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        /* Always add the noise, so there will be no need to recalculate when option toggles */
        let noise_reached = self.noise_reached(nearest);
        unsafe {
            noise_reached.write(noise_reached.read().wrapping_add(newnoise_level as u16));
        }
        crate::station_lifecycle::add_facility(st, StationFacility::Airport, tile, unsafe {
            &*self.s.lifecycle
        });
        (self.s.set_airport_details)(st, airport_type, layout, rotation.to_underlying());
        self.before_add_rect(ret, st, airport_area, StationRectMode::ADD_TRY);
        let owner = CompanyID::from_base((self.world().station_owner)(st));
        let index = crate::base_station_base::index(self.links().graphs, st);
        self.make_airport_tiles(st, spec, layout, tile, (owner, index));
        // `UpdateAirplanesOnNewStation`.
        unsafe {
            crate::aircraft::update_airplanes_on_new_station(self.s.aircraft, index);
        }
        unsafe {
            CompanyInfrastructure::add_airport(CompanyInfrastructure::get(self.shared, owner), 1);
        };
        self.after_station_tile_set_change(st, true, StationType::Airport);
        (self.s.station_view_invalidate)(st, -1);
        if unsafe { (*self.s.shared).settings() }.station_noise_level() {
            (self.s.town_view_dirty)(nearest);
        }
    }
    /// `RemoveAirport`: remove an airport.
    fn remove_airport(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        crate::witness::hit(crate::witness::STATION_CMD_REMOVE_AIRPORT);
        let world = crate::map_func::World::new(self.shared);
        let st = self.full_station(world.get_station_index(tile));
        if CompanyID::from_base((self.shared.current_company)()) != CompanyID::OWNER_WATER {
            unsafe {
                self.command.ownership(
                    cost.0,
                    CompanyID::from_base((self.world().station_owner)(st)),
                    TileIndex::from_base(0),
                );
            }
            if cost.failed() {
                return;
            }
        }
        cost.set(0);
        let index = crate::base_station_base::index(self.links().graphs, st);
        let mut from = 0;
        while let Some(v) = (self.shared.vehicle_next)(from) {
            let a = (self.s.aircraft_vehicle)(v);
            from = a.id + 1;
            // `Aircraft::Iterate()`.
            if v.r#type() != VehicleType::VEH_AIRCRAFT
                || !crate::aircraft::is_normal_aircraft(v.subtype())
            {
                continue;
            }
            let targetairport = unsafe { (&raw const (*a.state).targetairport).read() };
            let state = unsafe { (&raw const (*a.state).state).read() };
            if targetairport == index.base()
                && state != AirportMovementStates::FLYING.to_underlying()
            {
                return cost.error(STR_ERROR_AIRCRAFT_IN_THE_WAY);
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            // SAFETY: The table binds `airport_runtime` to the process-lifetime airport table
            // (`station_command_services.hpp`).
            let runtime = unsafe { &*self.s.airport_runtime };
            let (airport, spec) = crate::station_base::AirportHangars::of_station(st, runtime);
            // SAFETY: A slot of the static array or the dummy constant, which no call in the
            // loop changes.
            let r#as = unsafe { &*spec };
            for i in 0..crate::station_base::AirportHangars::get_num_hangars(r#as) {
                let tile_cur = airport.get_hangar_tile(i, r#as);
                crate::orders::order_backup_reset(
                    tile_cur,
                    false,
                    unsafe { &*self.s.vehicle }.orders(),
                );
                close_window_by_id(
                    WindowClass::WC_VEHICLE_DEPOT,
                    WindowNumber::from(tile_cur),
                    true,
                    0,
                );
            }
            /* The noise level is the noise from the airport and reduce it to account for the distance to the town center.
             * And as for construction, always remove it, even if the setting is not set, in order to avoid the
             * need of recalculation */
            let (nearest, dist) = self.airport_get_nearest_town_of(&world, st);
            let noise = self.get_airport_noise_level_for_distance(spec, dist);
            let noise_reached = self.noise_reached(nearest);
            unsafe {
                noise_reached.write(noise_reached.read().wrapping_sub(u16::from(noise)));
            }
            if unsafe { (*self.s.shared).settings() }.station_noise_level() {
                (self.s.town_view_dirty)(nearest);
            }
        }
        let airport = self.s.airport(st);
        for tile_cur in airport.tiles(world.dimensions) {
            if !crate::station_base::tile_belongs_to_airport(&world, index, tile_cur) {
                continue;
            }
            self.command.no_vehicle(ret.0, tile_cur);
            if ret.failed() {
                return cost.take(ret);
            }
            cost.add_cost(crate::company::price(Price::PR_CLEAR_STATION_AIRPORT));
            if flags.test(DoCommandFlag::Execute) {
                crate::ground::do_clear_square(tile_cur, self.shared);
                delete_newgrf_inspect_window(GrfSpecFeature::GSF_AIRPORTTILES, tile_cur.base());
            }
        }
        if flags.test(DoCommandFlag::Execute) {
            /* Clear the persistent storage. */
            (self.s.delete_airport_storage)(st);
            self.after_remove_rect(st, airport);
            (self.s.clear_airport)(st);
            (self.s.reset_facilities)(
                st,
                StationFacilities::from_element(StationFacility::Airport).base(),
            );
            (self.s.orders_dirty)();
            (self.s.station_view_invalidate)(st, -1);
            unsafe {
                CompanyInfrastructure::add_airport(
                    CompanyInfrastructure::get(
                        self.shared,
                        CompanyID::from_base((self.world().station_owner)(st)),
                    ),
                    u32::MAX,
                );
            };
            self.after_station_tile_set_change(st, false, StationType::Airport);
            delete_newgrf_inspect_window(GrfSpecFeature::GSF_AIRPORTS, u32::from(index.base()));
        }
    }
}
/// # Safety
/// The native iterator, spec, tables and distance output remain live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_airport_nearest(
    s: *const CommandServicesTable,
    spec: *const AirportSpec,
    rotation: u8,
    origin: u32,
    iterator: *mut TileIterator,
    distance: *mut u32,
) -> *const crate::town_type::TownHandle {
    let c = unsafe { Ctx::new(s) };
    let mut started = false;
    let it = std::iter::from_fn(|| {
        if started {
            (c.s.iterator_next)(iterator);
        }
        started = true;
        let tile = TileIndex::from_base((c.s.iterator_tile)(iterator));
        if tile == TileIndex::INVALID_TILE {
            None
        } else {
            Some(tile)
        }
    });
    let (town, mindist) = c.airport_get_nearest_town(
        spec,
        Direction::from_underlying(rotation),
        TileIndex::from_base(origin),
        it,
    );
    unsafe {
        distance.write(mindist);
    }
    town
}
/// `UpdateAirportsNoise`: recalculate the noise generated by the airports of
/// each town.
/// # Safety
/// Tables and serialized station/town pools remain live throughout this entry.
pub(crate) unsafe fn update_airports_noise(s: *const CommandServicesTable) {
    unsafe { Ctx::new(s) }.update_airports_noise();
}
/// [`update_airports_noise`] for C++.
/// # Safety
/// As [`update_airports_noise`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_update_airport_noise(s: *const CommandServicesTable) {
    unsafe { update_airports_noise(s) };
}
/// # Safety
/// Native tables and distinct result slots remain live for the serialized command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_build_airport(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    airport: u8,
    layout: u8,
    target: u16,
    adjacent: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_airport(
        c.c(cost),
        c.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildAirport {
            tile: TileIndex::from_base(tile),
            airport_type: airport,
            layout,
            station_to_join: StationID::from_base(target),
            allow_adjacent: adjacent,
        },
    );
}

/// `_dock_tileoffs_chkaround`.
const DOCK_TILEOFFS_CHKAROUND: [(i32, i32); 4] = [(-1, 0), (0, 0), (0, 0), (0, -1)];
/// `_dock_w_chk`.
const DOCK_W_CHK: [u16; 4] = [2, 1, 2, 1];
/// `_dock_h_chk`.
const DOCK_H_CHK: [u16; 4] = [1, 2, 1, 2];

/// `CmdBuildDock`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct CmdBuildDock {
    /// Tile where dock will be built.
    pub(crate) tile: TileIndex,
    /// Station ID to join (`NEW_STATION` if build new one).
    pub(crate) station_to_join: StationID,
    /// Allow docks directly adjacent to other docks.
    pub(crate) adjacent: bool,
}

impl PackCommand for CmdBuildDock {
    const PACKED_SIZE: usize = 7;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u16(self.station_to_join.base())
            .write_bool(self.adjacent);
    }
}

/// `CmdRemoveFromRailWaypoint`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveFromRailWaypoint {
    /// Tile of waypoint piece to remove.
    pub(crate) start: TileIndex,
    /// Other edge of the rect to remove.
    pub(crate) end: TileIndex,
    /// If set keep the rail.
    pub(crate) keep_rail: bool,
}

impl PackCommand for CmdRemoveFromRailWaypoint {
    const PACKED_SIZE: usize = 9;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.start.base())
            .write_u32(self.end.base())
            .write_bool(self.keep_rail);
    }
}

/// `CmdRemoveFromRailStation`'s parameters.
#[derive(Clone, Copy)]
pub(crate) struct CmdRemoveFromRailStation {
    /// Tile of station piece to remove.
    pub(crate) start: TileIndex,
    /// Other edge of the rect to remove.
    pub(crate) end: TileIndex,
    /// If set keep the rail.
    pub(crate) keep_rail: bool,
}

impl PackCommand for CmdRemoveFromRailStation {
    const PACKED_SIZE: usize = 9;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.start.base())
            .write_u32(self.end.base())
            .write_bool(self.keep_rail);
    }
}

impl Ctx<'_> {
    /// `IsPossibleDockingTile`.
    fn is_possible_docking_tile(&self, t: TileIndex) -> bool {
        match crate::map_func::World::new(self.shared).kind(t) {
            TileType::MP_WATER => {
                let world = crate::map_func::World::new(self.shared);
                if world.is_lock(t) && world.get_lock_part(t) == LockPart::Middle {
                    return false;
                }
            }
            TileType::MP_RAILWAY | TileType::MP_STATION | TileType::MP_TUNNELBRIDGE => (),
            _ => return false,
        }
        crate::track_func::track_status_to_track_bits(crate::movement::get_tile_track_status(
            self.shared,
            t,
            crate::transport_type::TransportType::TRANSPORT_WATER,
            0,
            DiagDirection::INVALID_DIAGDIR,
        )) != TrackBits::TRACK_BIT_NONE
    }
    /// `CheckForDockingTile`.
    /// `t + TileOffsByDiagDir(d)`, the neighbour `CheckForDockingTile` tests in direction `d`.
    fn docking_neighbour(&self, t: TileIndex, d: DiagDirection) -> TileIndex {
        t + self.map().tile_offs_by_diag_dir(d)
    }
    fn check_for_docking_tile(&self, t: TileIndex) {
        crate::witness::hit(crate::witness::STATION_CMD_CHECK_DOCKING);
        for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
            let tile = self.docking_neighbour(t, d);
            let world = crate::map_func::World::new(self.shared);
            if !world.is_valid_tile(tile) {
                continue;
            }
            if world.is_dock_tile(tile) && world.is_dock_water_part(tile) {
                let st = self.full_station(world.get_station_index(tile));
                self.area_add((self.s.docking_area)(st), t);
                world.set_docking_tile(t, true);
            }
            if world.is_tile_type(tile, TileType::MP_INDUSTRY) {
                let st = crate::industry::neutral_station(crate::industry::get_by_tile(
                    &world.types,
                    tile,
                ));
                if !st.is_null() {
                    self.area_add((self.s.docking_area)(st), t);
                    world.set_docking_tile(t, true);
                }
            }
            if world.is_tile_type(tile, TileType::MP_STATION) && world.is_oil_rig(tile) {
                let st = self.full_station(world.get_station_index(tile));
                self.area_add((self.s.docking_area)(st), t);
                world.set_docking_tile(t, true);
            }
        }
    }
    /// `UpdateStationDockingTiles`.
    fn update_station_docking_tiles(&self, st: *mut BaseStation) {
        (self.s.docking_clear)(st);
        /* For neutral stations, start with the industry area instead of dock area */
        let industry = (self.s.associated_industry)(st);
        let area = if industry.is_null() {
            Self::area((self.s.ship_station_area)(st))
        } else {
            crate::industry::location(industry)
        };
        if area.tile == TileIndex::INVALID_TILE {
            return;
        }
        let map = self.map();
        let x = map.tile_x(area.tile);
        let y = map.tile_y(area.tile);
        /* Expand the area by a tile on each side while
         * making sure that we remain inside the map. */
        let x2 = (x + u32::from(area.w) + 1).min(map.size_x());
        let x1 = x.saturating_sub(1);
        let y2 = (y + u32::from(area.h) + 1).min(crate::map_func::World::new(self.shared).size_y());
        let y1 = y.saturating_sub(1);
        let ta = TileArea::from_corners(
            map,
            self.shared.map_size(),
            map.tile_xy(x1, y1),
            map.tile_xy(x2 - 1, y2 - 1),
        );
        for tile in ta.tiles(map) {
            if crate::map_func::World::new(self.shared).is_valid_tile(tile)
                && self.is_possible_docking_tile(tile)
            {
                self.check_for_docking_tile(tile);
            }
        }
    }
    /// `RemoveDockingTile`.
    fn remove_docking_tile(&self, t: TileIndex) {
        for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
            let tile = t + self.map().tile_offs_by_diag_dir(d);
            let world = crate::map_func::World::new(self.shared);
            if !world.is_valid_tile(tile) {
                continue;
            }
            match world.kind(tile) {
                TileType::MP_STATION => {
                    let st = self.full_station(world.get_station_index(tile));
                    if !st.is_null() {
                        self.update_station_docking_tiles(st);
                    }
                }
                TileType::MP_INDUSTRY => {
                    let neutral = crate::industry::neutral_station(crate::industry::get_by_tile(
                        &world.types,
                        tile,
                    ));
                    if !neutral.is_null() {
                        self.update_station_docking_tiles(neutral);
                    }
                }
                _ => (),
            }
        }
    }
    /// `ClearDockingTilesCheckingNeighbours`: clear docking tile status from
    /// tiles around a removed dock, if the tile has no neighbours which would
    /// keep it as a docking tile.
    fn clear_docking_tiles_checking_neighbours(&self, tile: TileIndex) {
        /* Clear and maybe re-set docking tile */
        for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
            let docking_tile = tile + self.map().tile_offs_by_diag_dir(d);
            if !crate::map_func::World::new(self.shared).is_valid_tile(docking_tile) {
                continue;
            }
            if self.is_possible_docking_tile(docking_tile) {
                crate::map_func::World::new(self.shared).set_docking_tile(docking_tile, false);
                self.check_for_docking_tile(docking_tile);
            }
        }
    }
    /// `CmdBuildDock`'s execution: add the dock to the station and make the
    /// dock tiles.
    fn make_dock_station(
        &self,
        ret: Cost<'_>,
        st: *mut BaseStation,
        tile: TileIndex,
        direction: DiagDirection,
        wc: WaterClass,
        dock_area: TileArea,
    ) {
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        let world = crate::map_func::World::new(self.shared);
        self.area_add((self.s.ship_station_area)(st), tile);
        let flat_tile = tile + self.map().tile_offs_by_diag_dir(direction);
        self.area_add((self.s.ship_station_area)(st), flat_tile);
        crate::station_lifecycle::add_facility(st, StationFacility::Dock, tile, unsafe {
            &*self.s.lifecycle
        });
        self.before_add_rect(ret, st, dock_area, StationRectMode::ADD_TRY);
        let owner = CompanyID::from_base((self.world().station_owner)(st));
        /* If the water part of the dock is on a canal, update infrastructure counts.
         * This is needed as we've cleared that tile before.
         * Clearing object tiles may result in water tiles which are already accounted for in the water infrastructure total.
         * See: MakeWaterKeepingClass() */
        if wc == WaterClass::Canal
            && !(world.has_tile_water_class(flat_tile)
                && world.get_water_class(flat_tile) == WaterClass::Canal
                && world.is_tile_owner(
                    flat_tile,
                    CompanyID::from_base((self.shared.current_company)()),
                ))
        {
            unsafe {
                CompanyInfrastructure::add_water(
                    {
                        if infrastructure_ptr.is_null() {
                            infrastructure_ptr = CompanyInfrastructure::get(self.shared, owner);
                        }
                        infrastructure_ptr
                    },
                    1,
                );
            };
        }
        unsafe {
            CompanyInfrastructure::add_station(
                {
                    if infrastructure_ptr.is_null() {
                        infrastructure_ptr = CompanyInfrastructure::get(self.shared, owner);
                    }
                    infrastructure_ptr
                },
                2,
            );
        };
        (self.s.make_dock)(
            tile.base(),
            owner.base(),
            crate::base_station_base::index(self.links().graphs, st).base(),
            direction.to_underlying(),
            wc.to_underlying(),
        );
        self.update_station_docking_tiles(st);
        self.after_station_tile_set_change(st, true, StationType::Dock);
    }
    /// `CmdBuildDock`: build a dock/haven.
    fn cmd_build_dock(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        flags: DoCommandFlags,
        args: CmdBuildDock,
    ) {
        let CmdBuildDock {
            tile,
            mut station_to_join,
            adjacent,
        } = args;
        crate::witness::hit(crate::witness::STATION_CMD_BUILD_DOCK);
        let world = crate::map_func::World::new(self.shared);
        let reuse = station_to_join != StationID::NEW_STATION;
        if !reuse {
            station_to_join = StationID::Invalid;
        }
        let distant_join = station_to_join != StationID::Invalid;
        if distant_join
            && (!(self.s.distant_join)() || self.full_station(station_to_join).is_null())
        {
            return crate::command_func::cmd_error(cost);
        }
        let direction = get_inclined_slope_direction(world.tile_slope(tile));
        if direction == DiagDirection::INVALID_DIAGDIR {
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }
        let direction = reverse_diag_dir(direction);
        /* Docks cannot be placed on rapids */
        if world.has_tile_water_ground(tile) {
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }
        self.check_if_authority_allows_new_station(cost, tile, flags);
        if cost.failed() {
            return;
        }
        // `IsDockBridgeAboveOk`.
        self.default_bridge_above_ok(
            cost,
            tile,
            StationType::Dock,
            StationGfx::from_base(direction.to_underlying()),
        );
        if cost.failed() {
            return;
        }
        cost.set(crate::company::price(Price::PR_BUILD_STATION_DOCK));
        crate::landscape_cmd::clear_command(self.command, ret.0, tile, flags);
        if ret.failed() {
            return cost.take(ret);
        }
        cost.add_cost(ret.get_cost());
        let tile_cur = tile + self.map().tile_offs_by_diag_dir(direction);
        if !world.has_tile_water_ground(tile_cur) || !world.tile_flat(tile_cur) {
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }
        self.default_bridge_above_ok(
            ret,
            tile_cur,
            StationType::Dock,
            StationGfx::from_base(
                GFX_DOCK_BASE_WATER_PART + diag_dir_to_axis(direction).to_underlying(),
            ),
        );
        if ret.failed() {
            return cost.take(ret);
        }
        /* Get the water class of the water tile before it is cleared.*/
        let wc = world.get_water_class(tile_cur);
        let add_cost = !world.is_water_tile(tile_cur);
        crate::landscape_cmd::clear_command(self.command, ret.0, tile_cur, flags);
        if ret.failed() {
            return cost.take(ret);
        }
        if add_cost {
            cost.add_cost(ret.get_cost());
        }
        let tile_cur = tile_cur + self.map().tile_offs_by_diag_dir(direction);
        if !world.is_tile_type(tile_cur, TileType::MP_WATER) || !world.tile_flat(tile_cur) {
            return cost.error(STR_ERROR_SITE_UNSUITABLE);
        }
        let (dx, dy) = DOCK_TILEOFFS_CHKAROUND[usize::from(direction.to_underlying())];
        let dock_area = TileArea {
            tile: tile + self.map().diff(dx, dy),
            w: DOCK_W_CHK[usize::from(direction.to_underlying())],
            h: DOCK_H_CHK[usize::from(direction.to_underlying())],
        };
        /* middle */
        let mut st = self.find_joining_base_station(JoiningStation {
            out: ret,
            existing_station: StationID::Invalid,
            station_to_join,
            adjacent,
            ta: dock_area,
            waypoint: false,
            road: false,
            error_message: STR_ERROR_MUST_REMOVE_RAILWAY_STATION_FIRST,
        });
        if ret.failed() {
            return cost.take(ret);
        }
        /* Distant join */
        if st.is_null() && distant_join {
            st = self.full_station(station_to_join);
        }
        st = self.build_station_part(
            ret,
            st,
            flags,
            reuse,
            dock_area,
            StationNaming::STATIONNAMING_DOCK,
        );
        if ret.failed() {
            return cost.take(ret);
        }
        if !flags.test(DoCommandFlag::Execute) {
            return;
        }
        self.make_dock_station(ret, st, tile, direction, wc, dock_area);
    }
    /// `FindDockLandPart`: find the part of a dock that is land-based.
    fn find_dock_land_part(&self, t: TileIndex) -> TileIndex {
        let world = crate::map_func::World::new(self.shared);
        native_assert!(world.is_dock_tile(t));
        let gfx = world.get_station_gfx(t);
        if gfx.base() < GFX_DOCK_BASE_WATER_PART {
            return t;
        }
        for d in DiagDirection::range(DiagDirection::DIAGDIR_BEGIN, DiagDirection::DIAGDIR_END) {
            let tile = t + self.map().tile_offs_by_diag_dir(d);
            if !world.is_valid_tile(tile) {
                continue;
            }
            if !world.is_dock_tile(tile) {
                continue;
            }
            if world.get_station_gfx(tile).base() < GFX_DOCK_BASE_WATER_PART
                && tile
                    + self
                        .map()
                        .tile_offs_by_diag_dir(world.get_dock_direction(tile))
                    == t
            {
                return tile;
            }
        }
        TileIndex::INVALID_TILE
    }
    /// `RemoveDock`'s update of all ships going to the station's removed dock.
    fn update_ships_for_removed_dock(&self, st: *mut BaseStation) {
        let index = crate::base_station_base::index(self.links().graphs, st);
        let mut from = 0;
        while let Some(s) = (self.shared.vehicle_next)(from) {
            let identity = (self.s.aircraft_vehicle)(s);
            from = identity.id + 1;
            /* Find all ships going to our dock. */
            if s.r#type() != VehicleType::VEH_SHIP
                || s.current_order().get_destination().to_station_id() != index
            {
                continue;
            }
            /* Find ships that are marked as "loading" but are no longer on a
             * docking tile. Force them to leave the station (as they were loading
             * on the removed dock). */
            if s.current_order().get_type() == OrderType::OT_LOADING {
                let tile = s.tile();
                let world = crate::map_func::World::new(self.shared);
                if !(world.is_docking_tile(tile)
                    && crate::ship_control::is_ship_destination_tile(&world, tile, index))
                {
                    crate::vehicle::visits::leave_station(s, self.vehicle().visits());
                }
            }
            /* If we no longer have a dock, mark the order as invalid and send
             * the ship to the next order (or, if there is none, make it
             * wander the world). */
            if s.current_order().get_type() == OrderType::OT_GOTO_STATION
                && !StationFacilities::from_base((self.world().facilities)(st))
                    .test(StationFacility::Dock)
            {
                let ship = crate::ship_control::Ship::of(s);
                crate::ship_control::set_dest_tile(
                    ship,
                    crate::ship_control::get_order_station_location(self.vehicle(), ship, index),
                );
            }
        }
    }
    /// `RemoveDock`: remove a dock.
    fn remove_dock(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        crate::witness::hit(crate::witness::STATION_CMD_REMOVE_DOCK);
        let st =
            self.full_station(crate::map_func::World::new(self.shared).get_station_index(tile));
        let owner = CompanyID::from_base((self.world().station_owner)(st));
        unsafe {
            self.command
                .ownership(cost.0, owner, TileIndex::from_base(0));
        }
        if cost.failed() {
            return;
        }
        if !crate::map_func::World::new(self.shared).is_dock_tile(tile) {
            return crate::command_func::cmd_error(cost);
        }
        let tile1 = self.find_dock_land_part(tile);
        if tile1 == TileIndex::INVALID_TILE {
            return crate::command_func::cmd_error(cost);
        }
        let tile2 = tile1
            + self.map().tile_offs_by_diag_dir(
                crate::map_func::World::new(self.shared).get_dock_direction(tile1),
            );
        self.command.no_vehicle(cost.0, tile1);
        if cost.succeeded() {
            self.command.no_vehicle(cost.0, tile2);
        }
        if cost.failed() {
            return;
        }
        if flags.test(DoCommandFlag::Execute) {
            crate::ground::do_clear_square(tile1, self.shared);
            (self.shared.mark_dirty)(tile1.base());
            unsafe {
                crate::water::make_water_keeping_class(
                    self.shared,
                    &*(self.shared.water_services)(),
                    &*self.s.restoration,
                    tile2,
                    owner,
                );
            }
            self.after_remove_tile(st, tile1);
            self.after_remove_tile(st, tile2);
            // `MakeShipStationAreaSmaller`.
            let ship_station = self
                .make_station_area_smaller(Self::area((self.s.ship_station_area)(st)), |tile| {
                    self.tile_belongs_to_ship_station(st, tile)
                });
            (self.s.set_ship_area)(st, ship_station);
            self.update_station_docking_tiles(st);
            if ship_station.tile == TileIndex::INVALID_TILE {
                (self.s.set_ship_area)(
                    st,
                    TileArea {
                        tile: TileIndex::INVALID_TILE,
                        w: 0,
                        h: 0,
                    },
                );
                (self.s.docking_clear)(st);
                (self.s.reset_facilities)(
                    st,
                    StationFacilities::from_element(StationFacility::Dock).base(),
                );
                (self.s.orders_dirty)();
            }
            unsafe {
                CompanyInfrastructure::add_station(
                    CompanyInfrastructure::get(self.shared, owner),
                    2_u32.wrapping_neg(),
                );
            };
            self.after_station_tile_set_change(st, false, StationType::Dock);
            self.clear_docking_tiles_checking_neighbours(tile1);
            self.clear_docking_tiles_checking_neighbours(tile2);
            self.update_ships_for_removed_dock(st);
        }
        cost.set(crate::company::price(Price::PR_CLEAR_STATION_DOCK));
    }
    /// `BuildOilRig`.
    fn build_oil_rig(&self, ret: Cost<'_>, tile: TileIndex) {
        crate::witness::hit(crate::witness::STATION_CMD_BUILD_OILRIG);
        if !(self.s.station_available)() {
            debug!(
                misc,
                0,
                "Can't allocate station for oilrig at 0x{:X}, reverting to oilrig only",
                tile.base()
            );
            return;
        }
        let st = (self.s.new_station)(tile.base());
        crate::station::spatial::insert(self.shared, st);
        (self.s.set_town)(
            st,
            crate::town::spatial::closest_town_from_tile(self.shared, tile, u32::MAX),
        );
        (self.s.set_string_id)(
            st,
            crate::station_lifecycle::generate_station_name(
                st,
                tile,
                StationNaming::STATIONNAMING_OILRIG,
                unsafe { &*self.s.lifecycle },
            )
            .base(),
        );
        /* Mark industry as associated both ways */
        let i = crate::industry::get_by_tile(&crate::map_func::World::new(self.shared).types, tile);
        (self.s.set_associated_industry)(st, i);
        // SAFETY: The live industry of the tile; one field-sized store.
        unsafe { (*i).neutral_station = st.cast() };
        crate::animated_tile::delete_animated_tile(tile, false);
        (self.s.make_oilrig)(
            tile.base(),
            crate::base_station_base::index(self.links().graphs, st).base(),
            crate::map_func::World::new(self.shared)
                .get_water_class(tile)
                .to_underlying(),
        );
        (self.s.set_station_owner)(st, CompanyID::OWNER_NONE.base());
        (self.s.set_airport_kind_rotation)(
            st,
            AirportTypes::AT_OILRIG.to_underlying(),
            Direction::DIR_N.to_underlying(),
        );
        self.area_add(self.s.airport_area_of(st), tile);
        self.area_add((self.s.ship_station_area)(st), tile);
        (self.s.set_facilities)(
            st,
            (StationFacilities::from_element(StationFacility::Airport)
                | StationFacilities::from_element(StationFacility::Dock))
            .base(),
        );
        (self.s.set_build_date)(st, crate::timer_game_common::calendar_date().base());
        self.update_station_docking_tiles(st);
        self.before_add_tile(ret, st, tile, StationRectMode::ADD_FORCE);
        (self.s.virtual_coord)(st);
        /* An industry tile has now been replaced with a station tile, this may change the overlap between station catchments and industry tiles.
         * Recalculate the station catchment for all stations currently in the industry's nearby list.
         * Clear the industry's station nearby list first because Station::RecomputeCatchment cannot remove nearby industries in this case. */
        if self.shared.settings().station_serve_neutral() {
            let c = self.catchment();
            let industry = (c.c.associated_industry)(st);
            let list = crate::industry::stations_near(industry);
            // SAFETY: Live industry owner; the set is moved into a local before the visits.
            let nearby = unsafe { std::mem::take(&mut *list) };
            unsafe { (*list).clear() };
            for near in nearby.entries() {
                self.recompute_catchment(near.station, true);
                unsafe {
                    crate::station_service::update_station_acceptance(
                        near.station,
                        true,
                        &*self.s.station,
                    );
                }
            }
        }
        self.recompute_catchment(st, false);
        unsafe {
            crate::station_service::update_station_acceptance(st, false, &*self.s.station);
        }
    }
    /// `DeleteOilRig`.
    fn delete_oil_rig(&self, tile: TileIndex) {
        crate::witness::hit(crate::witness::STATION_CMD_DELETE_OILRIG);
        let st =
            self.full_station(crate::map_func::World::new(self.shared).get_station_index(tile));
        unsafe {
            crate::water::make_water_keeping_class(
                self.shared,
                &*(self.shared.water_services)(),
                &*self.s.restoration,
                tile,
                CompanyID::OWNER_NONE,
            );
        }
        /* The oil rig station is not supposed to be shared with anything else */
        let expected_facility = StationFacilities::from_element(StationFacility::Airport)
            | StationFacilities::from_element(StationFacility::Dock);
        native_assert!(crate::map_func::World::new(self.shared).assertions() => StationFacilities::from_base((self.world().facilities)(st)) == expected_facility
                && (self.s.airport_type)(st) == AirportTypes::AT_OILRIG.to_underlying());
        let industry = (self.s.associated_industry)(st);
        if !industry.is_null() && crate::industry::neutral_station(industry) == st {
            /* Don't leave dangling neutral station pointer */
            // SAFETY: The live industry the station is associated with; one field-sized store.
            unsafe { (*industry).neutral_station = std::ptr::null_mut() };
        }
        (self.world().delete_station)(st);
    }
    /// `HasStationInUse`: tests whether the company's vehicles have this
    /// station in orders. If `include_company`, only check vehicles of
    /// `company`, otherwise only check vehicles of other companies.
    fn has_station_in_use(
        &self,
        station: StationID,
        include_company: bool,
        company: CompanyID,
    ) -> bool {
        // SAFETY: The links' vehicle resolver is installed for every entry that holds the
        // links.
        let orders = unsafe { &*self.links().vehicle_resolver }.vehicle.orders();
        for orderlist in crate::orders::iterate_lists(orders) {
            let v = orderlist.get_first_shared_vehicle(orders);
            native_check!(v.is_some());
            // Past a returning assertion the original dereferences null; stop natively.
            let Some(v) = v else {
                crate::services_assert::not_reached()
            };
            if (v.owner() == company) != include_company {
                continue;
            }
            for index in 0..orderlist.len() {
                let order = orderlist.order(index).view();
                if order.get_destination() == station
                    && (order.is_type(OrderType::OT_GOTO_STATION)
                        || order.is_type(OrderType::OT_GOTO_WAYPOINT))
                {
                    return true;
                }
            }
        }
        false
    }
}
/// # Safety
/// Tables and distinct native result slots are live for this serialized command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_build_dock(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    flags: u16,
    tile: u32,
    target: u16,
    adjacent: bool,
) {
    let c = unsafe { Ctx::new(s) };
    c.cmd_build_dock(
        c.c(cost),
        c.c(ret),
        DoCommandFlags::from_base(flags),
        CmdBuildDock {
            tile: TileIndex::from_base(tile),
            station_to_join: StationID::from_base(target),
            adjacent,
        },
    );
}

/// # Safety
/// Tables and the station shell remain live; no owner borrow spans reentry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_update_docking(
    s: *const CommandServicesTable,
    st: *mut BaseStation,
) {
    unsafe { Ctx::new(s) }.update_station_docking_tiles(st);
}
/// `RemoveDockingTile`: the direct Rust entry.
/// # Safety
/// Tables and serialized map/pools remain live for this call.
pub(crate) unsafe fn remove_docking_tile(s: *const CommandServicesTable, tile: TileIndex) {
    // SAFETY: the caller supplies the process-lifetime tables under the game-state mutex.
    unsafe { Ctx::new(s) }.remove_docking_tile(tile);
}
/// `ClearDockingTilesCheckingNeighbours`.
/// # Safety
/// As `check_possible_docking`.
pub(crate) unsafe fn clear_docking_tiles_checking_neighbours(
    s: *const CommandServicesTable,
    tile: TileIndex,
) {
    // SAFETY: the caller supplies the process-lifetime tables under the game-state mutex.
    unsafe { Ctx::new(s) }.clear_docking_tiles_checking_neighbours(tile);
}
/// Shared direct Rust entry for the original guarded docking registration.
/// # Safety
/// Services and the original valid tile remain live for the synchronous call.
pub(crate) unsafe fn check_possible_docking(s: *const CommandServicesTable, tile: TileIndex) {
    // SAFETY: the caller supplies the process-lifetime tables under the game-state mutex.
    let c = unsafe { Ctx::new(s) };
    if c.is_possible_docking_tile(tile) {
        c.check_for_docking_tile(tile);
    }
}
/// `CheckForDockingTile`: mark the supplied tile as a docking tile if it is suitable for
/// docking. Tiles surrounding the tile are tested to be docks with correct orientation.
/// # Safety
/// As `check_possible_docking`.
pub(crate) unsafe fn check_for_docking_tile(s: *const CommandServicesTable, t: TileIndex) {
    // SAFETY: the caller supplies the process-lifetime tables under the game-state mutex.
    unsafe { Ctx::new(s) }.check_for_docking_tile(t);
}
/// # Safety
/// Tables and the original valid tile remain live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_possible_docking_abi(
    s: *const CommandServicesTable,
    tile: u32,
) -> u8 {
    u8::from(unsafe { Ctx::new(s) }.is_possible_docking_tile(TileIndex::from_base(tile)))
}
/// # Safety
/// Tables and serialized map/pools remain live for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_check_docking(
    s: *const CommandServicesTable,
    tile: u32,
) {
    unsafe { Ctx::new(s) }.check_for_docking_tile(TileIndex::from_base(tile));
}
/// `BuildOilRig`. The station rectangle's `BeforeAddTile` result is discarded in a
/// cost of its own, as the original's temporary is.
/// # Safety
/// Tables and serialized map/pools remain live for this call, which can reenter
/// industry and station state.
pub(crate) unsafe fn build_oil_rig(s: *const CommandServicesTable, tile: TileIndex) {
    let c = unsafe { Ctx::new(s) };
    // SAFETY: The cost lives for the synchronous body only.
    unsafe { crate::command::with_cost(c.cost, |ret| c.build_oil_rig(ret, tile)) };
}
/// `DeleteOilRig`.
/// # Safety
/// Tables remain live; the canonical oilrig shell is destroyed during this call.
pub(crate) unsafe fn delete_oil_rig(s: *const CommandServicesTable, tile: TileIndex) {
    unsafe { Ctx::new(s) }.delete_oil_rig(tile);
}
/// # Safety
/// As `build_oil_rig`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_build_oilrig(
    s: *const CommandServicesTable,
    tile: u32,
) {
    unsafe { build_oil_rig(s, TileIndex::from_base(tile)) };
}
/// # Safety
/// As `delete_oil_rig`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_delete_oilrig(
    s: *const CommandServicesTable,
    tile: u32,
) {
    unsafe { delete_oil_rig(s, TileIndex::from_base(tile)) };
}
/// # Safety
/// Tables and order/vehicle pools remain live under the game-state mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_in_orders_abi(
    s: *const CommandServicesTable,
    station: u16,
    include_company: bool,
    company: u8,
) -> u8 {
    u8::from(unsafe { Ctx::new(s) }.has_station_in_use(
        StationID::from_base(station),
        include_company,
        CompanyID::from_base(company),
    ))
}

impl Ctx<'_> {
    /// `ClearTile_Station`'s `DoCommandFlag::Auto` errors.
    fn auto_clear(&self, cost: Cost<'_>, tile: TileIndex) {
        let has_tram = || {
            crate::map_func::World::new(self.shared)
                .has_tile_road_type(tile, RoadTramType::RTT_TRAM)
        };
        let error = match crate::map_func::World::new(self.shared).get_station_type(tile) {
            StationType::Rail => STR_ERROR_MUST_DEMOLISH_RAILROAD,
            StationType::RailWaypoint | StationType::RoadWaypoint => {
                STR_ERROR_BUILDING_MUST_BE_DEMOLISHED
            }
            StationType::Airport => STR_ERROR_MUST_DEMOLISH_AIRPORT_FIRST,
            StationType::Truck => {
                if has_tram() {
                    STR_ERROR_MUST_DEMOLISH_CARGO_TRAM_STATION_FIRST
                } else {
                    STR_ERROR_MUST_DEMOLISH_TRUCK_STATION_FIRST
                }
            }
            StationType::Bus => {
                if has_tram() {
                    STR_ERROR_MUST_DEMOLISH_PASSENGER_TRAM_STATION_FIRST
                } else {
                    STR_ERROR_MUST_DEMOLISH_BUS_STATION_FIRST
                }
            }
            StationType::Buoy => STR_ERROR_BUOY_IN_THE_WAY,
            StationType::Dock => STR_ERROR_MUST_DEMOLISH_DOCK_FIRST,
            StationType::Oilrig => {
                (self.cost.error_param)(
                    cost.0,
                    STR_ERROR_GENERIC_OBJECT_IN_THE_WAY.base(),
                    u64::from(STR_INDUSTRY_NAME_OIL_RIG.base()),
                );
                return;
            }
            _ => StringID::INVALID_STRING_ID,
        };
        cost.error(error);
    }
    /// `CanRemoveRoadWithStop`: check if a drive-through road stop tile can be
    /// cleared. Road stops built on town-owned roads check the conditions that
    /// would allow clearing of the original road.
    fn can_remove_road_with_stop(&self, cost: Cost<'_>, tile: TileIndex, flags: DoCommandFlags) {
        let road_world = crate::map_func::World::new(self.shared);
        /* Water flooding can always clear road stops. */
        if CompanyID::from_base((self.shared.current_company)()) == CompanyID::OWNER_WATER {
            return cost.zero();
        }
        if road_world.get_road_type(tile, RoadTramType::RTT_TRAM) != RoadType::INVALID_ROADTYPE {
            let tram_owner = road_world.get_road_owner(tile, RoadTramType::RTT_TRAM);
            if tram_owner != CompanyID::OWNER_NONE {
                unsafe {
                    self.command
                        .ownership(cost.0, tram_owner, TileIndex::from_base(0));
                }
                if cost.failed() {
                    return;
                }
            }
        }
        if road_world.get_road_type(tile, RoadTramType::RTT_ROAD) != RoadType::INVALID_ROADTYPE {
            let road_owner = road_world.get_road_owner(tile, RoadTramType::RTT_ROAD);
            if road_owner == CompanyID::OWNER_TOWN {
                let bits = crate::road_map::get_any_road_bits(
                    self.shared,
                    tile,
                    RoadTramType::RTT_ROAD,
                    false,
                );
                // SAFETY: The shared table returns the static immutable road command table.
                crate::road_cmd::check_allow_remove_road(
                    unsafe { &*(self.shared.road_commands)() },
                    cost.0,
                    flags,
                    crate::road_cmd::CheckAllowRemoveRoad {
                        tile,
                        remove: bits,
                        owner: CompanyID::OWNER_TOWN,
                        rtt: RoadTramType::RTT_ROAD,
                        town_check: true,
                    },
                );
                if cost.failed() {
                    return;
                }
            } else if road_owner != CompanyID::OWNER_NONE {
                unsafe {
                    self.command
                        .ownership(cost.0, road_owner, TileIndex::from_base(0));
                }
                if cost.failed() {
                    return;
                }
            }
        }
        cost.zero();
    }
    /// `ClearTile_Station`: clear a single tile of a station.
    fn clear_tile_station(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
    ) {
        crate::witness::hit(crate::witness::STATION_CMD_CLEAR);
        if flags.test(DoCommandFlag::Auto) {
            return self.auto_clear(cost, tile);
        }
        match crate::map_func::World::new(self.shared).get_station_type(tile) {
            StationType::Rail => self.remove_rail_station(cost, ret, error, flags, tile, false),
            StationType::RailWaypoint => {
                self.remove_rail_station(cost, ret, error, flags, tile, true);
            }
            StationType::Airport => self.remove_airport(cost, ret, tile, flags),
            StationType::Truck | StationType::Bus => {
                if crate::map_func::World::new(self.shared).is_drive_through_stop_tile(tile) {
                    self.can_remove_road_with_stop(cost, tile, flags);
                    if cost.failed() {
                        return;
                    }
                }
                self.remove_road_stop(cost, tile, flags, -1);
            }
            StationType::RoadWaypoint => {
                self.can_remove_road_with_stop(cost, tile, flags);
                if cost.succeeded() {
                    self.remove_road_waypoint_stop(cost, tile, flags, -1);
                }
            }
            StationType::Buoy => self.remove_buoy(cost, tile, flags),
            StationType::Dock => self.remove_dock(cost, tile, flags),
            _ => crate::command_func::cmd_error(cost),
        }
    }
    /// `TerraformTile_Station`.
    fn terraform_tile_station(
        &self,
        cost: Cost<'_>,
        tile: TileIndex,
        flags: DoCommandFlags,
        z_new: i32,
        tileh_new: Slope,
    ) {
        crate::witness::hit(crate::witness::STATION_CMD_TERRAFORM);
        let world = crate::map_func::World::new(self.shared);
        if self.shared.settings().build_on_slopes()
            && crate::autoslope::autoslope_enabled(self.shared)
            /* TODO: If you implement newgrf callback 149 'land slope check', you have to decide what to do with it here.
             *       TTDP does not call it.
             */
            && world.tile_max_z(tile) == z_new.wrapping_add(get_slope_max_z(tileh_new))
        {
            let allowed = match world.get_station_type(tile) {
                StationType::RailWaypoint | StationType::Rail => (self.s.autoslope_axis)(
                    tile.base(),
                    z_new,
                    tileh_new.to_underlying(),
                    self.get_rail_station_axis(tile).to_underlying(),
                ),
                StationType::Airport => true,
                StationType::Truck | StationType::Bus | StationType::RoadWaypoint => {
                    if world.is_drive_through_stop_tile(tile) {
                        (self.s.autoslope_axis)(
                            tile.base(),
                            z_new,
                            tileh_new.to_underlying(),
                            world.get_drive_through_stop_axis(tile).to_underlying(),
                        )
                    } else {
                        crate::autoslope::autoslope_check_for_entrance_edge(
                            &world,
                            tile,
                            z_new,
                            tileh_new,
                            world.get_bay_road_stop_dir(tile),
                        )
                    }
                }
                _ => false,
            };
            if allowed {
                return cost.set(crate::company::price(Price::PR_BUILD_FOUNDATION));
            }
        }
        crate::landscape_cmd::clear_command(self.command, cost.0, tile, flags);
    }
    /// `ChangeTileOwner_Station`'s removal of a drive-through road stop for a
    /// bankrupt owner: `CMD_REMOVE_FROM_ROAD_WAYPOINT` or `CMD_REMOVE_ROAD_STOP`.
    fn remove_drive_through_stop_for_bankrupt(
        &self,
        cost: Cost<'_>,
        ret: Cost<'_>,
        error: Cost<'_>,
        tile: TileIndex,
    ) {
        let station_type = crate::map_func::World::new(self.shared).get_station_type(tile);
        self.nested(
            cost,
            tile,
            DoCommandFlags::from_element(DoCommandFlag::Execute)
                | DoCommandFlags::from_element(DoCommandFlag::Bankrupt),
            |flags| {
                if station_type == StationType::RoadWaypoint {
                    self.cmd_remove_from_road_waypoint(
                        cost,
                        ret,
                        error,
                        flags,
                        CmdRemoveFromRoadWaypoint {
                            start: tile,
                            end: tile,
                        },
                    );
                } else {
                    self.cmd_remove_road_stop(
                        cost,
                        ret,
                        error,
                        flags,
                        CmdRemoveRoadStop {
                            tile,
                            width: 1,
                            height: 1,
                            stop_type: if station_type == StationType::Truck {
                                RoadStopType::Truck
                            } else {
                                RoadStopType::Bus
                            },
                            remove_road: false,
                        },
                    );
                }
            },
        );
    }
    /// `ChangeTileOwner_Station`.
    fn change_tile_owner_station(&self, context: StationOwnerChange<'_>) {
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut new_infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        // Resolve at the first original access; the raw pointer retains no Rust borrow.
        let mut old_infrastructure_ptr: *mut CompanyInfrastructure = std::ptr::null_mut();
        let StationOwnerChange {
            ownership,
            cost,
            ret,
            error,
            tile,
            old_owner,
            new_owner,
        } = context;
        crate::witness::hit(crate::witness::STATION_CMD_CHANGE_OWNER);
        let world = crate::map_func::World::new(self.shared);
        if world.is_any_road_stop_tile(tile) {
            for rtt in [RoadTramType::RTT_ROAD, RoadTramType::RTT_TRAM] {
                /* Update all roadtypes, no matter if they are present */
                if world.get_road_owner(tile, rtt) == old_owner {
                    let rt = world.get_road_type(tile, rtt);
                    if rt != RoadType::INVALID_ROADTYPE {
                        /* A drive-through road-stop has always two road bits. No need to dirty windows here, we'll redraw the whole screen anyway. */
                        unsafe {
                            CompanyInfrastructure::add_road(
                                {
                                    if old_infrastructure_ptr.is_null() {
                                        old_infrastructure_ptr =
                                            CompanyInfrastructure::get(self.shared, old_owner);
                                    }
                                    old_infrastructure_ptr
                                },
                                rt,
                                2_u32.wrapping_neg(),
                            );
                        };
                        if new_owner != Owner::INVALID_OWNER {
                            unsafe {
                                CompanyInfrastructure::add_road(
                                    {
                                        if new_infrastructure_ptr.is_null() {
                                            new_infrastructure_ptr =
                                                CompanyInfrastructure::get(self.shared, new_owner);
                                        }
                                        new_infrastructure_ptr
                                    },
                                    rt,
                                    2,
                                );
                            };
                        }
                    }
                    world.set_road_owner(
                        tile,
                        rtt,
                        if new_owner == Owner::INVALID_OWNER {
                            CompanyID::OWNER_NONE
                        } else {
                            new_owner
                        },
                    );
                }
            }
        }
        if !crate::tile_map::is_tile_owner(self.shared, tile, old_owner) {
            return;
        }
        if new_owner != Owner::INVALID_OWNER {
            /* Update company infrastructure counts. Only do it here
             * if the new owner is valid as otherwise the clear
             * command will do it for us. No need to dirty windows
             * here, we'll redraw the whole screen anyway.*/
            let old_infrastructure = {
                if old_infrastructure_ptr.is_null() {
                    old_infrastructure_ptr = CompanyInfrastructure::get(self.shared, old_owner);
                }
                old_infrastructure_ptr
            };
            let new_infrastructure = {
                if new_infrastructure_ptr.is_null() {
                    new_infrastructure_ptr = CompanyInfrastructure::get(self.shared, new_owner);
                }
                new_infrastructure_ptr
            };
            let station_type = world.get_station_type(tile);
            /* Update counts for underlying infrastructure. */
            match station_type {
                StationType::Rail | StationType::RailWaypoint => {
                    if !self.is_station_tile_blocked(tile) {
                        let rt = world.get_rail_type(tile);
                        unsafe {
                            CompanyInfrastructure::add_rail(old_infrastructure, rt, u32::MAX);
                        };
                        unsafe {
                            CompanyInfrastructure::add_rail(new_infrastructure, rt, 1);
                        };
                    }
                }
                /* Road stops were already handled above. */
                StationType::Buoy | StationType::Dock
                    if world.get_water_class(tile) == crate::water_map::WaterClass::Canal =>
                {
                    unsafe {
                        CompanyInfrastructure::add_water(old_infrastructure, u32::MAX);
                    };
                    unsafe {
                        CompanyInfrastructure::add_water(new_infrastructure, 1);
                    };
                }
                _ => (),
            }
            /* Update station tile count. */
            if !world.is_buoy(tile) && !world.is_airport(tile) {
                unsafe {
                    CompanyInfrastructure::add_station(old_infrastructure, u32::MAX);
                };
                unsafe {
                    CompanyInfrastructure::add_station(new_infrastructure, 1);
                };
            }
            /* for buoys, owner of tile is owner of water, st->owner == OWNER_NONE */
            world.set_tile_owner(tile, new_owner);
            (self.s.station_list_classes_invalidate)();
        } else if world.is_drive_through_stop_tile(tile) {
            /* Remove the drive-through road stop */
            self.remove_drive_through_stop_for_bankrupt(cost, ret, error, tile);
            native_assert!(world.assertions() => world.is_tile_type(tile, TileType::MP_ROAD));
            /* Change owner of tile and all roadtypes */
            // SAFETY: Nested removal has returned; the native slots can be reused.
            unsafe {
                crate::tile_owner::change_tile_owner(ownership, tile, old_owner, new_owner);
            };
        } else {
            crate::landscape_cmd::clear_command(
                self.command,
                cost.0,
                tile,
                DoCommandFlags::from_element(DoCommandFlag::Execute)
                    | DoCommandFlags::from_element(DoCommandFlag::Bankrupt),
            );
            /* Set tile owner of water under (now removed) buoy and dock to OWNER_NONE.
             * Update owner of buoy if it was not removed (was in orders).
             * Do not update when owned by OWNER_WATER (sea and rivers). */
            if (world.is_tile_type(tile, TileType::MP_WATER) || world.is_buoy_tile(tile))
                && world.is_tile_owner(tile, old_owner)
            {
                world.set_tile_owner(tile, CompanyID::OWNER_NONE);
            }
        }
    }
}
/// `ClearTile_Station`.
/// # Safety
/// Tables, three distinct native result slots and serialized map/pools remain live.
pub(crate) unsafe fn clear_tile_station(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    error: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
) {
    // SAFETY: The caller's tables are live and immutable for the call.
    let c = unsafe { Ctx::new(s) };
    c.clear_tile_station(c.c(cost), c.c(ret), c.c(error), tile, flags);
}
/// [`clear_tile_station`] for the native facade, which a kept fixture calls.
/// # Safety
/// As [`clear_tile_station`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_clear(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    ret: *mut CommandCost,
    error: *mut CommandCost,
    tile: u32,
    flags: u16,
) {
    // SAFETY: This export's contract, which is `clear_tile_station`'s.
    unsafe {
        clear_tile_station(
            s,
            cost,
            ret,
            error,
            TileIndex::from_base(tile),
            DoCommandFlags::from_base(flags),
        );
    }
}
/// `TerraformTile_Station`.
/// # Safety
/// Tables and native output slot remain live for the serialized tile proc.
pub(crate) unsafe fn terraform_tile_station(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    tile: TileIndex,
    flags: DoCommandFlags,
    z_new: i32,
    tileh_new: Slope,
) {
    // SAFETY: The caller's tables are live and immutable for the call.
    let c = unsafe { Ctx::new(s) };
    c.terraform_tile_station(c.c(cost), tile, flags, z_new, tileh_new);
}
/// [`terraform_tile_station`] for the native facade, which a kept fixture calls.
/// # Safety
/// As [`terraform_tile_station`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_terraform(
    s: *const CommandServicesTable,
    cost: *mut CommandCost,
    tile: u32,
    flags: u16,
    z: i32,
    slope: u8,
) {
    // SAFETY: This export's contract, which is `terraform_tile_station`'s.
    unsafe {
        terraform_tile_station(
            s,
            cost,
            TileIndex::from_base(tile),
            DoCommandFlags::from_base(flags),
            z,
            Slope::from_underlying(slope),
        );
    }
}
/// # Safety
/// Tables, native result slots and serialized map/pools remain live.
/// `ChangeTileOwner_Station`.
pub(crate) unsafe fn change_tile_owner_station(
    s: *const CommandServicesTable,
    ownership: &crate::tile_owner::Context,
    tile: TileIndex,
    old_owner: crate::company_type::Owner,
    new_owner: crate::company_type::Owner,
) {
    let c = unsafe { Ctx::new(s) };
    c.change_tile_owner_station(StationOwnerChange {
        ownership,
        cost: c.c(ownership.cost),
        ret: c.c(ownership.ret),
        error: c.c(ownership.error),
        tile,
        old_owner,
        new_owner,
    });
}

impl Ctx<'_> {
    /// `CanExpandRailStation`: check whether we can expand the rail part of
    /// the given station; returns the expanded `new_ta`.
    fn can_expand_rail_station(
        &self,
        out: Cost<'_>,
        st: *const BaseStation,
        new_ta: TileArea,
    ) -> TileArea {
        let cur_ta = self.s.train_station(st);
        let map = self.map();
        /* determine new size of train station region.. */
        let x = map.tile_x(cur_ta.tile).min(map.tile_x(new_ta.tile));
        let y = map.tile_y(cur_ta.tile).min(map.tile_y(new_ta.tile));
        let new_ta = TileArea {
            tile: map.tile_xy(x, y),
            w: (map
                .tile_x(cur_ta.tile)
                .wrapping_add(u32::from(cur_ta.w))
                .max(map.tile_x(new_ta.tile).wrapping_add(u32::from(new_ta.w)))
                .wrapping_sub(x)) as u16,
            h: (map
                .tile_y(cur_ta.tile)
                .wrapping_add(u32::from(cur_ta.h))
                .max(map.tile_y(new_ta.tile).wrapping_add(u32::from(new_ta.h)))
                .wrapping_sub(y)) as u16,
        };
        /* make sure the final size is not too big. */
        let station_spread = (self.s.spread)();
        if new_ta.w > u16::from(station_spread) || new_ta.h > u16::from(station_spread) {
            out.error(STR_ERROR_STATION_TOO_SPREAD_OUT);
        } else {
            out.zero();
        }
        new_ta
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDStationCommandServices" ["probe"] => CommandServicesTable {
        shared,
        station,
        rail,
        cost,
        command,
        authority,
        spread,
        default_bridge_info,
        tile_area,
        rail_spec,
        links,
        base_move_sign,
        waypoint_move_sign,
        virtual_coord,
        catchment_dirty,
        facility_widget,
        station_available,
        new_station,
        set_town,
        lifecycle,
        have_rating,
        road_waypoint,
        name_equals,
        set_name,
        flip_airport_closed,
        distant_join,
        rail_association,
        set_train_area,
        last_train,
        train,
        custom_rail_index,
        make_rail_station,
        close_station_inspect,
        set_custom_rail_index,
        set_random_bits,

        set_tile_flags,
        reset_facilities,
        orders_dirty,
        vehicle,
        stop_on_town_road,
        stop_on_competitor_road,
        set_stop_head,
        stop_area,
        clear_stop_area,
        make_drive_stop,
        make_bay_stop,
        set_custom_road_index,
        custom_road_index,

        remove_stop_tile_data,
        close_stop_inspect,
        set_road_waypoint_area,
        road_vehicle_owner,
        order_station_location,
        aircraft,
        airport_runtime,
        iterator_tile,
        iterator_next,
        town_max_noise,
        station_town,
        airport_tile,
        airport_type,
        airport_rotation,
        airport_airplanes,
        set_airport_details,
        make_airport,
        airport_area,

        station_view_invalidate,
        town_view_dirty,
        aircraft_vehicle,
        delete_airport_storage,
        clear_airport,
        clear,
        restoration,
        set_ship_area,
        ship_station_area,
        docking_clear,
        docking_area,
        make_dock,
        make_oilrig,
        set_station_owner,
        set_airport_kind_rotation,
        set_associated_industry,
        set_facilities,
        set_build_date,
        associated_industry,
        autoslope_axis,
        station_list_classes_invalidate,
        clear_cached_name,
        clear_name,
        make_buoy,
        make_rail_waypoint,
        new_waypoint,
        road_waypoint_tile_area,
        set_facility_bits,
        set_location,
        set_road_waypoint,
        set_string_id,
        string_id,
        waypoint_available,
        waypoint_default_name,
        waypoint_view_invalidate,
    };
    "OpenTTDStationArea" ["probe"] => TileArea {
        tile,
        w,
        h,
    };
    "OpenTTDStationBridgeInfo" ["probe"] => BridgeSpan {
        data,
        size,
    };
    "OpenTTDStationSpecIndex" ["probe"] => SpecIndex {
        value,
        valid,
    };
}

#[cfg(test)]
mod docking_tests {
    use crate::direction_type::DiagDirection;
    use crate::map_func::{TileTypeAllocation, fixture};
    use crate::tile_type::TileIndex;
    use crate::tilearea::TileArea;
    use std::cell::{Cell, RefCell};

    thread_local! {
        /// The stations whose docking area `CheckForDockingTile` extends.
        static DOCKING_AREAS: RefCell<Vec<*mut crate::station::BaseStation>> =
            const { RefCell::new(Vec::new()) };
        /// The docking area of every station.
        static AREA: Cell<TileArea> = const { Cell::new(TileArea { tile: TileIndex::INVALID_TILE, w: 0, h: 0 }) };
    }
    extern "C" fn docking_area(st: *mut crate::station::BaseStation) -> *mut TileArea {
        DOCKING_AREAS.with_borrow_mut(|areas| areas.push(st));
        AREA.with(Cell::as_ptr)
    }

    /// A buoy on a 64x64 map with freeform edges off may sit at x = 0 or y = 0.
    /// Pinned `water_cmd.cpp:197` adds `TileOffsByDiagDir` by hand, so at the native
    /// `_DEBUG` projection the north-east neighbour of (0, 5) is the void tile
    /// (63, 4) and that of (0, 0) wraps past the map, both without assertions;
    /// `TileAdd` would assert on the same steps. Each in-range neighbour is an industry
    /// tile of industry 0, which has no neutral station, so nothing docks. Then each valid
    /// neighbour in turn is of industry 1, whose neutral station the path extends to the
    /// buoy; a neighbour past the map is not valid and is not read.
    #[test]
    fn docking_neighbours_wrap_at_the_north_edge_under_native_debug() {
        if crate::services_assert::isolate_test_record(
            "station_cmd::docking_tests::docking_neighbours_wrap_at_the_north_edge_under_native_debug",
        ) {
            return;
        }
        let mut base: Vec<_> = (0..64 * 64)
            .map(|_| crate::map_func::BaseTileLayout {
                kind: crate::tile_type::TileType::MP_INDUSTRY.to_underlying() << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: 0,
            })
            .collect();
        let mut extended: Vec<_> = (0..64 * 64)
            .map(|_| crate::map_func::ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        // The buoys themselves are clear tiles.
        base[320].kind = crate::tile_type::TileType::MP_CLEAR.to_underlying() << 4;
        base[0].kind = crate::tile_type::TileType::MP_CLEAR.to_underlying() << 4;
        fixture::set(
            TileTypeAllocation {
                // Write-capable: production stores through the descriptor.
                base: base.as_mut_ptr().cast_const(),
                extended: extended.as_mut_ptr().cast_const(),
                count: 64 * 64,
                assertions: true,
            },
            6,
        );
        let movement = crate::test_tables::MOVEMENT;
        let mut shared = crate::test_tables::SHARED;
        shared.map = fixture::statics();
        shared.movement = Box::leak(Box::new(movement));
        let mut table = crate::test_tables::STATION_COMMANDS;
        table.docking_area = docking_area;
        table.shared = Box::leak(Box::new(shared));
        table.cost = &crate::test_tables::COMMAND_COSTS;
        table.command = &crate::test_tables::COMMANDS;
        // SAFETY: Every table outlives the context; no map reset occurs.
        let ctx = unsafe { super::Ctx::new(&raw const table) };
        let industries = crate::industry::record::fixture::TestIndustries::new();
        industries.add_at(0, |_| ());
        let station = std::ptr::dangling_mut::<crate::station_type::Station>();
        industries.add_at(1, |i| i.neutral_station = station);
        // Each buoy's four neighbours in direction order, then the valid ones the path reads.
        let cases: [(u32, [u32; 4], &[u32]); 2] = [
            // (0, 5): NE wraps to (63, 4), then SE, SW and NW.
            (320, [319, 384, 321, 256], &[319, 384, 321, 256]),
            // (0, 0): NE and NW leave the map below tile 0 and are not valid.
            (0, [u32::MAX, 64, 1, 0xffff_ffc0], &[64, 1]),
        ];
        for (buoy, neighbours, read) in cases {
            crate::services_assert::clear_failures();
            crate::map_func::with_native_debug(true, || {
                let computed = [0, 1, 2, 3].map(|d| {
                    ctx.docking_neighbour(
                        TileIndex::from_base(buoy),
                        DiagDirection::from_underlying(d),
                    )
                    .base()
                });
                assert_eq!(computed, neighbours, "buoy {buoy}");
                ctx.check_for_docking_tile(TileIndex::from_base(buoy));
            });
            assert_eq!(DOCKING_AREAS.take(), []);
            assert_eq!(crate::services_assert::failure_count(), 0, "buoy {buoy}");
            let world = crate::map_func::World::new(ctx.shared);
            let tile = TileIndex::from_base(buoy);
            // A docking tile is a water tile.
            world.make_sea(tile, || false);
            for &neighbour in read {
                let _ = world.types.set_m2(TileIndex::from_base(neighbour), 1);
                world.set_docking_tile(tile, false);
                AREA.set(TileArea {
                    tile: TileIndex::INVALID_TILE,
                    w: 0,
                    h: 0,
                });
                crate::map_func::with_native_debug(true, || ctx.check_for_docking_tile(tile));
                assert_eq!(
                    DOCKING_AREAS.take(),
                    [station.cast()],
                    "neighbour {neighbour}"
                );
                let area = AREA.get();
                assert_eq!((area.tile, area.w, area.h), (tile, 1, 1));
                assert!(world.is_docking_tile(tile));
                let _ = world.types.set_m2(TileIndex::from_base(neighbour), 0);
            }
            assert_eq!(crate::services_assert::failure_count(), 0, "buoy {buoy}");
        }
        // The same north-east step through TileAdd fails its x assertion.
        crate::map_func::with_native_debug(true, || {
            let _ = ctx
                .map()
                .tile_add_by_diag_dir(TileIndex::from_base(320), DiagDirection::DIAGDIR_NE);
        });
        assert_eq!(crate::services_assert::failure_count(), 1);
        fixture::set(
            TileTypeAllocation {
                base: std::ptr::null(),
                extended: std::ptr::null(),
                count: 0,
                assertions: true,
            },
            6,
        );
    }

    thread_local! {
        static TOWN_COUNT_READS: Cell<u32> = const { Cell::new(0) };
    }
    /// `Town::GetNumItems()` of a game with no town, counting each read.
    extern "C" fn no_towns() -> usize {
        TOWN_COUNT_READS.set(TOWN_COUNT_READS.get() + 1);
        0
    }

    /// `AirportGetNearestTown` asserts `Town::GetNumItems() > 0` first. Under the native
    /// assertion policy the count is read once and the failed check reaches the native
    /// assertion; with the policy off the count is not read at all.
    #[test]
    fn nearest_town_of_an_airport_asserts_a_town_exists_under_the_policy_only() {
        if crate::services_assert::isolate_test_record(
            "station_cmd::docking_tests::nearest_town_of_an_airport_asserts_a_town_exists_under_the_policy_only",
        ) {
            return;
        }
        let movement = crate::test_tables::MOVEMENT;
        let mut shared = crate::test_tables::SHARED;
        shared.map = fixture::statics();
        shared.movement = Box::leak(Box::new(movement));
        shared.town_count = no_towns;
        let mut table = crate::test_tables::STATION_COMMANDS;
        table.authority = &crate::test_tables::TOWN_AUTHORITY;
        table.shared = Box::leak(Box::new(shared));
        table.cost = &crate::test_tables::COMMAND_COSTS;
        table.command = &crate::test_tables::COMMANDS;
        let spec = crate::newgrf_airport::AirportSpec {
            size_x: 1,
            size_y: 1,
            ..crate::newgrf_airport::AirportSpec::DEFAULT
        };
        for assertions in [true, false] {
            fixture::set(
                TileTypeAllocation {
                    base: std::ptr::null(),
                    extended: std::ptr::null(),
                    count: 0,
                    assertions,
                },
                6,
            );
            TOWN_COUNT_READS.set(0);
            crate::services_assert::clear_failures();
            // SAFETY: Every table outlives the context; no map reset occurs.
            let ctx = unsafe { super::Ctx::new(&raw const table) };
            let (nearest, _) = ctx.airport_get_nearest_town(
                &raw const spec,
                crate::direction_type::Direction::DIR_N,
                TileIndex::from_base(0),
                std::iter::empty(),
            );
            assert!(nearest.is_null());
            assert_eq!(
                TOWN_COUNT_READS.get(),
                u32::from(assertions),
                "policy {assertions}"
            );
            assert_eq!(
                crate::services_assert::failure_count(),
                usize::from(assertions),
                "policy {assertions}"
            );
        }
        fixture::set(
            TileTypeAllocation {
                base: std::ptr::null(),
                extended: std::ptr::null(),
                count: 0,
                assertions: true,
            },
            6,
        );
    }
}

#[cfg(test)]
mod packing_tests {
    use super::*;
    use crate::script_object::packed;

    /// Each argument struct with distinct field values packs to the little-endian bytes of
    /// its command's parameters in their order and native widths (`misc/endian_buffer.hpp`),
    /// as the network and `ScriptObject::DoPlanned` read them.
    #[test]
    fn arguments_pack_as_the_native_parameter_tuple() {
        // CmdBuildRailStation(flags, TileIndex tile_org, RailType rt, Axis axis, uint8_t numtracks, uint8_t plat_len, StationClassID spec_class, uint16_t spec_index, StationID station_to_join, bool adjacent)
        assert_eq!(
            packed(&CmdBuildRailStation {
                tile_org: TileIndex::from_base(0x1413_1211),
                rt: crate::rail_type::RailType::from_underlying(0x15),
                axis: crate::direction_type::Axis::from_underlying(0x16),
                numtracks: 0x17,
                plat_len: 0x18,
                spec_class: crate::newgrf_station::StationClassID::from_underlying(0x1A19),
                spec_index: 0x1C1B,
                station_to_join: crate::station_type::StationID::from_base(0x1E1D),
                adjacent: false,
            }),
            [
                0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E,
                0x00
            ]
        );
        // CmdBuildRoadStop(flags, TileIndex tile, uint8_t width, uint8_t length, RoadStopType stop_type, bool is_drive_through, DiagDirection ddir, RoadType rt, RoadStopClassID spec_class, uint16_t spec_index, StationID station_to_join, bool adjacent)
        assert_eq!(
            packed(&CmdBuildRoadStop {
                tile: TileIndex::from_base(0x2322_2120),
                width: 0x24,
                length: 0x25,
                stop_type: crate::station_type::RoadStopType::from_underlying(0x26),
                is_drive_through: false,
                ddir: crate::direction_type::DiagDirection::from_underlying(0x28),
                rt: crate::road_type::RoadType::from_underlying(0x29),
                spec_class: crate::newgrf_roadstop::RoadStopClassID::from_underlying(0x2B2A),
                spec_index: 0x2D2C,
                station_to_join: crate::station_type::StationID::from_base(0x2F2E),
                adjacent: true,
            }),
            [
                0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x00, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D,
                0x2E, 0x2F, 0x01
            ]
        );
        // CmdRemoveRoadStop(flags, TileIndex tile, uint8_t width, uint8_t height, RoadStopType stop_type, bool remove_road)
        assert_eq!(
            packed(&CmdRemoveRoadStop {
                tile: TileIndex::from_base(0x3433_3231),
                width: 0x35,
                height: 0x36,
                stop_type: crate::station_type::RoadStopType::from_underlying(0x37),
                remove_road: true,
            }),
            [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x01]
        );
        // CmdBuildDock(flags, TileIndex tile, StationID station_to_join, bool adjacent)
        assert_eq!(
            packed(&CmdBuildDock {
                tile: TileIndex::from_base(0x3C3B_3A39),
                station_to_join: crate::station_type::StationID::from_base(0x3E3D),
                adjacent: false,
            }),
            [0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x00]
        );
        // CmdRemoveFromRailStation(flags, TileIndex start, TileIndex end, bool keep_rail)
        assert_eq!(
            packed(&CmdRemoveFromRailStation {
                start: TileIndex::from_base(0x4342_4140),
                end: TileIndex::from_base(0x4746_4544),
                keep_rail: true,
            }),
            [0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x01]
        );
        // CmdRemoveFromRailWaypoint(flags, TileIndex start, TileIndex end, bool keep_rail)
        assert_eq!(
            packed(&CmdRemoveFromRailWaypoint {
                start: TileIndex::from_base(0x4C4B_4A49),
                end: TileIndex::from_base(0x504F_4E4D),
                keep_rail: false,
            }),
            [0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F, 0x50, 0x00]
        );
    }
}
