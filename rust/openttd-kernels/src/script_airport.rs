/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build airports (`script_airport.cpp`): the airport types' figures, an
//! existing airport's hangars and type, and the noise and town of an airport at a tile.
//!
//! An airport type names a slot of the spec array, whose address never changes and whose
//! contents change only while GRFs load, so a spec found once per entry is read in place to its
//! end. Stations follow the contract of `script_station.rs`.
//!
//! `GetNumHangars` and `GetHangarOfAirport` read the station of a tile without a null check, as
//! the original does: a waypoint's tile is outside their domain.

use crate::airport::AirportTypes;
use crate::base_station_base::{self, BaseStation, Station};
use crate::company::price;
use crate::economy_type::Price;
use crate::landscape_cmd::CmdLandscapeClear;
use crate::newgrf_airport::{self, AirportSpec};
use crate::raw_field::read_field;
use crate::script_companymode;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host::{self, Services};
use crate::script_object::CommandPlan;
use crate::script_station::{
    STATION_JOIN_ADJACENT, STATION_NEW, StationType, get_station_with_type, is_valid_station,
};
use crate::script_tile::is_station_tile;
use crate::station_base::{Airport, AirportHangars};
use crate::station_cmd::{self, CmdBuildAirport};
use crate::station_map::is_hangar_in;
use crate::station_type::{CA_UNMODIFIED, StationFacility, StationID};
use crate::tile_type::{TileIndex, TileType};
use crate::town_type::TownID;

/// `ScriptAirport::AirportType`: the types of airports available in the game, over the enum's
/// `unsigned int`: a negative number a script passes is above every type. These values represent
/// part of the in-game `AirportTypes` enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
pub struct AirportType(u32);
impl AirportType {
    /// Invalid airport.
    pub const AT_INVALID: Self = Self(AirportTypes::AT_INVALID.to_underlying() as u32);
    /// `(AirportType)NUM_AIRPORTS`.
    const NUM_AIRPORTS: Self = Self(AirportTypes::NUM_AIRPORTS.to_underlying() as u32);

    /// The type as the `uint8_t` that `AirportSpec::Get` and `CMD_BUILD_AIRPORT` take.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the script AirportType converted to a uint8_t parameter"
    )]
    const fn game_type(self) -> u8 {
        self.0 as u8
    }
}

/// `ScriptAirport::PlaneType`: the types of planes, over the enum's signed `int`. These values
/// represent part of the in-game values, which are not defined in an enum: an aircraft
/// engine's `subtype`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneType(i32);
crate::enum_type::impl_underlying!(PlaneType, i32; from_underlying);
impl PlaneType {
    /// An invalid `PlaneType`.
    pub const PT_INVALID: Self = Self(-1);
}

/// `ScriptAirport::IsAirportInformationAvailable`: the airport's spec when it is, for the
/// queries that read it.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
fn get_information(r#type: AirportType) -> Option<*const AirportSpec> {
    if r#type >= AirportType::NUM_AIRPORTS {
        return None;
    }
    let r#as = AirportSpec::get(r#type.game_type()).cast_const();
    read_field!(r#as, enabled).then_some(r#as)
}

/// `ScriptAirport::IsValidAirportType`: the airport's spec when it is.
#[expect(unsafe_code, reason = "reads a spec slot in place")]
fn get_available(r#type: AirportType) -> Option<*const AirportSpec> {
    // SAFETY: A slot of the static array, under the module's contract.
    get_information(r#type)
        .filter(|&r#as| unsafe { AirportSpec::is_available(r#as, newgrf_airport::runtime()) })
}

/// `ScriptAirport::IsValidAirportType`: checks whether the given `AirportType` is valid and
/// available.
pub(crate) fn is_valid_airport_type(r#type: AirportType) -> bool {
    get_available(r#type).is_some()
}

/// `ScriptAirport::IsAirportInformationAvailable`: can you get information on this airport type?
pub(crate) fn is_airport_information_available(r#type: AirportType) -> bool {
    get_information(r#type).is_some()
}

/// `ScriptAirport::GetPrice`: get the cost to build this `AirportType`. `Money` saturates.
#[expect(unsafe_code, reason = "field-sized loads of a spec slot")]
pub(crate) fn get_price(r#type: AirportType) -> i64 {
    get_available(r#type).map_or(-1, |r#as| {
        price(Price::PR_BUILD_STATION_AIRPORT)
            .saturating_mul(i64::from(read_field!(r#as, size_x)))
            .saturating_mul(i64::from(read_field!(r#as, size_y)))
    })
}

/// `ScriptAirport::IsHangarTile`: checks whether the given tile is actually a tile with a hangar.
pub(crate) fn is_hangar_tile(s: &Services, tile: TileIndex) -> bool {
    let w = script_host::world(s);
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_STATION) && is_hangar_in(&w, tile, newgrf_airport::runtime())
}

/// `ScriptAirport::IsAirportTile`: checks whether the given tile is actually a tile with an
/// airport.
pub(crate) fn is_airport_tile(s: &Services, tile: TileIndex) -> bool {
    let w = script_host::world(s);
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_STATION) && w.is_airport(tile)
}

/// `ScriptAirport::GetAirportWidth`: get the width of this type of airport.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn get_airport_width(r#type: AirportType) -> i64 {
    get_information(r#type).map_or(-1, |r#as| i64::from(read_field!(r#as, size_x)))
}

/// `ScriptAirport::GetAirportHeight`: get the height of this type of airport.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn get_airport_height(r#type: AirportType) -> i64 {
    get_information(r#type).map_or(-1, |r#as| i64::from(read_field!(r#as, size_y)))
}

/// `ScriptAirport::GetAirportCoverageRadius`: get the coverage radius of this type of airport.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn get_airport_coverage_radius(s: &Services, r#type: AirportType) -> i64 {
    get_information(r#type).map_or(-1, |r#as| {
        let c = crate::station::Ctx::from_shared(s.command.shared);
        i64::from(if (c.c.modified_catchment)() {
            u32::from(read_field!(r#as, catchment))
        } else {
            CA_UNMODIFIED
        })
    })
}

/// `ScriptAirport::BuildAirport`: builds a airport with tile at the topleft corner.
pub(crate) fn build_airport(
    s: &Services,
    tile: TileIndex,
    r#type: AirportType,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    let shared = s.command.shared;
    if !enforce_company_mode_valid(shared) {
        return false;
    }
    if !enforce_precondition(script_host::world(s).is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_valid_airport_type(r#type)) {
        return false;
    }
    if !enforce_precondition(
        station_id == STATION_NEW
            || station_id == STATION_JOIN_ADJACENT
            || is_valid_station(shared, station_id),
    ) {
        return false;
    }

    plan.write(&CmdBuildAirport {
        tile,
        airport_type: r#type.game_type(),
        layout: 0,
        station_to_join: if is_valid_station(shared, station_id) {
            station_id
        } else {
            StationID::Invalid
        },
        allow_adjacent: station_id != STATION_JOIN_ADJACENT,
    });
    true
}

/// `ScriptAirport::RemoveAirport`: removes an airport.
pub(crate) fn remove_airport(s: &Services, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(script_host::world(s).is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_airport_tile(s, tile) || is_hangar_tile(s, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// The checks `GetNumHangars` and `GetHangarOfAirport` share: the station of the tile when it
/// has an airport and the script may query it.
fn get_airport_station(s: &Services, tile: TileIndex) -> Option<*mut BaseStation> {
    let shared = s.command.shared;
    if !enforce_deity_or_company_mode_valid(shared) {
        return None;
    }
    let w = script_host::world(s);
    if !w.is_valid_tile(tile) {
        return None;
    }
    if !w.is_tile_type(tile, TileType::MP_STATION) {
        return None;
    }

    let st = Station::get_by_tile(&w, tile);
    if base_station_base::owner(st) != script_host::get_company()
        && script_companymode::is_valid(shared)
    {
        return None;
    }
    base_station_base::facilities(st)
        .test(StationFacility::Airport)
        .then_some(st)
}

/// `ScriptAirport::GetNumHangars`: get the number of hangars of the airport.
#[expect(unsafe_code, reason = "borrows a spec slot for the call")]
pub(crate) fn get_num_hangars(s: &Services, tile: TileIndex) -> i64 {
    get_airport_station(s, tile).map_or(-1, |st| {
        let spec = crate::station_base::station_airport_get_spec(st, newgrf_airport::runtime());
        // SAFETY: A live spec, under the module's contract.
        i64::from(AirportHangars::get_num_hangars(unsafe { &*spec }))
    })
}

/// `ScriptAirport::GetHangarOfAirport`: get the first hangar tile of the airport.
#[expect(unsafe_code, reason = "borrows a spec slot for the call")]
pub(crate) fn get_hangar_of_airport(s: &Services, tile: TileIndex) -> TileIndex {
    let Some(st) = get_airport_station(s, tile) else {
        return TileIndex::INVALID_TILE;
    };
    let (airport, spec) = AirportHangars::of_station(st, newgrf_airport::runtime());
    // SAFETY: A live spec, under the module's contract.
    let spec = unsafe { &*spec };
    if AirportHangars::get_num_hangars(spec) < 1 {
        return TileIndex::INVALID_TILE;
    }

    airport.get_hangar_tile(0, spec)
}

/// `ScriptAirport::GetAirportType`: get the `AirportType` of an existing airport.
pub(crate) fn get_airport_type(s: &Services, tile: TileIndex) -> AirportType {
    let w = script_host::world(s);
    if !is_station_tile(&w, tile) {
        return AirportType::AT_INVALID;
    }

    let station_id = w.get_station_index(tile);

    get_station_with_type(s.command.shared, station_id, StationType::STATION_AIRPORT)
        .map_or(AirportType::AT_INVALID, |st| {
            AirportType(u32::from(Airport::r#type(st)))
        })
}

/// The checks `GetNoiseLevelIncrease` and `GetNearestTown` share: the airport's spec when its
/// first layout fits on the map at the tile.
#[expect(unsafe_code, reason = "reads a spec slot in place")]
fn get_information_at(
    s: &Services,
    tile: TileIndex,
    r#type: AirportType,
) -> Option<*const AirportSpec> {
    if !script_host::world(s).is_valid_tile(tile) {
        return None;
    }
    // SAFETY: A slot of the static array, under the module's contract.
    get_information(r#type).filter(|&r#as| unsafe {
        AirportSpec::is_within_map_bounds(r#as, 0, tile, newgrf_airport::runtime())
    })
}

/// `ScriptAirport::GetNoiseLevelIncrease`: get the noise that will be added to the nearest town
/// if an airport was built at this tile.
pub(crate) fn get_noise_level_increase(s: &Services, tile: TileIndex, r#type: AirportType) -> i64 {
    let Some(r#as) = get_information_at(s, tile, r#type) else {
        return -1;
    };

    if s.command.shared.settings().station_noise_level() {
        return i64::from(station_cmd::airport_noise_level_at(
            newgrf_airport::runtime().commands(),
            r#as,
            tile,
        ));
    }

    1
}

/// `ScriptAirport::GetNearestTown`: get the `TownID` of the town whose local authority will
/// influence an airport at some tile.
pub(crate) fn get_nearest_town(s: &Services, tile: TileIndex, r#type: AirportType) -> TownID {
    get_information_at(s, tile, r#type).map_or(TownID::Invalid, |r#as| {
        station_cmd::airport_nearest_town_at(newgrf_airport::runtime().commands(), r#as, tile)
    })
}

/// `ScriptAirport::GetMaintenanceCostFactor`: get the maintenance cost factor of an airport type.
#[expect(unsafe_code, reason = "a field-sized load of a spec slot")]
pub(crate) fn get_maintenance_cost_factor(r#type: AirportType) -> i64 {
    get_information(r#type).map_or(0, |r#as| i64::from(read_field!(r#as, maintenance_cost)))
}

/// `ScriptAirport::GetMonthlyMaintenanceCost`: get the monthly maintenance cost of an airport
/// type. The factor times the `Money` saturates before the shift.
pub(crate) fn get_monthly_maintenance_cost(r#type: AirportType) -> i64 {
    if !is_airport_information_available(r#type) {
        return -1;
    }

    price(Price::PR_INFRASTRUCTURE_AIRPORT).saturating_mul(get_maintenance_cost_factor(r#type)) >> 3
}

/// `ScriptAirport::GetAirportNumHelipads`: get the number of helipads of this airport type.
#[expect(
    unsafe_code,
    reason = "a field-sized load of a spec slot, and the leaf that reads its state machine"
)]
pub(crate) fn get_airport_num_helipads(r#type: AirportType) -> i64 {
    get_information(r#type).map_or(-1, |r#as| {
        let fsm = read_field!(r#as, fsm);
        // SAFETY: The constant state machine of a live spec.
        i64::from(unsafe { (newgrf_airport::runtime().aircraft().helipads)(fsm) })
    })
}

// The exports below are the native `ScriptAirport` facade's shims, which pass IDs, tiles and
// script enums as their base integers.

/// `ScriptAirport::IsValidAirportType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_is_valid_type(r#type: AirportType) -> u8 {
    u8::from(is_valid_airport_type(r#type))
}

/// `ScriptAirport::IsAirportInformationAvailable`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_is_information_available(r#type: AirportType) -> u8 {
    u8::from(is_airport_information_available(r#type))
}

/// `ScriptAirport::GetPrice`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_price(r#type: AirportType) -> i64 {
    get_price(r#type)
}

/// `ScriptAirport::IsHangarTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_is_hangar_tile(s: &Services, tile: u32) -> u8 {
    u8::from(is_hangar_tile(s, TileIndex::from_base(tile)))
}

/// `ScriptAirport::IsAirportTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_is_airport_tile(s: &Services, tile: u32) -> u8 {
    u8::from(is_airport_tile(s, TileIndex::from_base(tile)))
}

/// `ScriptAirport::GetAirportWidth`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_width(r#type: AirportType) -> i64 {
    get_airport_width(r#type)
}

/// `ScriptAirport::GetAirportHeight`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_height(r#type: AirportType) -> i64 {
    get_airport_height(r#type)
}

/// `ScriptAirport::GetAirportCoverageRadius`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_coverage_radius(
    s: &Services,
    r#type: AirportType,
) -> i64 {
    get_airport_coverage_radius(s, r#type)
}

/// `ScriptAirport::GetNumHangars`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_num_hangars(s: &Services, tile: u32) -> i64 {
    get_num_hangars(s, TileIndex::from_base(tile))
}

/// `ScriptAirport::GetHangarOfAirport`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_hangar_of_airport(s: &Services, tile: u32) -> u32 {
    get_hangar_of_airport(s, TileIndex::from_base(tile)).base()
}

/// `ScriptAirport::BuildAirport`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_build(
    plan: &mut CommandPlan,
    s: &Services,
    tile: u32,
    r#type: AirportType,
    station_id: u16,
) -> u8 {
    u8::from(build_airport(
        s,
        TileIndex::from_base(tile),
        r#type,
        StationID::from_base(station_id),
        plan,
    ))
}

/// `ScriptAirport::RemoveAirport`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_remove(
    plan: &mut CommandPlan,
    s: &Services,
    tile: u32,
) -> u8 {
    u8::from(remove_airport(s, TileIndex::from_base(tile), plan))
}

/// `ScriptAirport::GetAirportType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_type(s: &Services, tile: u32) -> AirportType {
    get_airport_type(s, TileIndex::from_base(tile))
}

/// `ScriptAirport::GetNoiseLevelIncrease`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_noise_level_increase(
    s: &Services,
    tile: u32,
    r#type: AirportType,
) -> i64 {
    get_noise_level_increase(s, TileIndex::from_base(tile), r#type)
}

/// `ScriptAirport::GetNearestTown`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_nearest_town(
    s: &Services,
    tile: u32,
    r#type: AirportType,
) -> u16 {
    get_nearest_town(s, TileIndex::from_base(tile), r#type).base()
}

/// `ScriptAirport::GetMaintenanceCostFactor`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_maintenance_cost_factor(r#type: AirportType) -> i64 {
    get_maintenance_cost_factor(r#type)
}

/// `ScriptAirport::GetMonthlyMaintenanceCost`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_monthly_maintenance_cost(r#type: AirportType) -> i64 {
    get_monthly_maintenance_cost(r#type)
}

/// `ScriptAirport::GetAirportNumHelipads`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_airport_num_helipads(r#type: AirportType) -> i64 {
    get_airport_num_helipads(r#type)
}
