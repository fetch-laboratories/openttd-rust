/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query stations (`script_station.cpp`): validity, the cargo waiting at and
//! planned to pass a station, its ratings, coverage and parts, and the airport's open state.
//!
//! Each entry resolves its station once, through [`get_valid_station`]: the original's repeated
//! `IsValidStation` and `HasStationType` calls have no write between them. A record a lookup
//! returns is live, the caller holds the game-state mutex, and no callback runs between the
//! lookup and the last read.

use crate::airport::AirportBlock;
use crate::base_station_base::{self, BaseStation, Station};
use crate::bitmath_func::has_exactly_one_bit;
use crate::cargo_type::CargoType;
use crate::math::to_percent8;
use crate::script_basestation::is_usable;
use crate::script_cargo::is_valid_cargo;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host;
use crate::script_map::{distance_manhattan, distance_square};
use crate::script_object::CommandPlan;
use crate::script_road::{self, RoadType};
use crate::script_town;
use crate::services::Services;
use crate::station_base::{Airport, GoodsEntry, get_primary_road_stop};
use crate::station_cmd::CmdOpenCloseAirport;
use crate::station_type::{
    CA_BUS, CA_DOCK, CA_NONE, CA_TRAIN, CA_TRUCK, CA_UNMODIFIED, RoadStopType, StationFacilities,
    StationFacility, StationID,
};
use crate::tile_type::{TileIndex, TileType};
use crate::town_type::TownID;

/// `ScriptBaseStation::STATION_NEW`: build a new station.
pub(crate) const STATION_NEW: StationID = StationID::NEW_STATION;
/// `ScriptBaseStation::STATION_JOIN_ADJACENT`: join an neighbouring station if one exists.
pub(crate) const STATION_JOIN_ADJACENT: StationID = StationID::ADJACENT_STATION;
/// `ScriptBaseStation::STATION_INVALID`: invalid station id.
pub(crate) const STATION_INVALID: StationID = StationID::Invalid;

/// `ScriptStation::StationType`: type of stations known in the game, over the enum's `unsigned
/// int`. These values represent part of the in-game `StationFacilities` enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StationType(u32);
impl StationType {
    /// Train station.
    pub const STATION_TRAIN: Self = Self::of(StationFacility::Train);
    /// Truck station.
    pub const STATION_TRUCK_STOP: Self = Self::of(StationFacility::TruckStop);
    /// Bus station.
    pub const STATION_BUS_STOP: Self = Self::of(StationFacility::BusStop);
    /// Airport.
    pub const STATION_AIRPORT: Self = Self::of(StationFacility::Airport);
    /// Dock.
    pub const STATION_DOCK: Self = Self::of(StationFacility::Dock);

    #[expect(
        clippy::cast_lossless,
        reason = "`u32::from` is not callable in a const initializer"
    )]
    const fn of(facility: StationFacility) -> Self {
        Self(StationFacilities::from_element(facility).base() as u32)
    }

    /// `(station_type & other) != 0`, of `DECLARE_ENUM_AS_BIT_SET(ScriptStation::StationType)`.
    pub(crate) const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// `static_cast<StationFacilities>(station_type)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the bit set's conversion from the script StationType to its uint8_t"
    )]
    pub(crate) const fn facilities(self) -> StationFacilities {
        StationFacilities::from_base(self.0 as u8)
    }
}

/// `ScriptStation::IsValidStation`: the station when it is valid, for the queries that read it.
pub(crate) fn get_valid_station(
    shared: &Services,
    station_id: StationID,
) -> Option<*mut BaseStation> {
    if !enforce_deity_or_company_mode_valid(shared) {
        return None;
    }
    let st = Station::get_if_valid(shared, station_id);
    is_usable(st).then_some(st)
}

/// `ScriptStation::IsValidStation`: checks whether the given station is valid and owned by
/// you.
pub(crate) fn is_valid_station(shared: &Services, station_id: StationID) -> bool {
    get_valid_station(shared, station_id).is_some()
}

/// `ScriptStation::GetStationID`: get the `StationID` of a tile, if there is a station.
pub(crate) fn get_station_id(s: &script_host::Services, tile: TileIndex) -> StationID {
    let w = script_host::world(s);
    if !w.is_valid_tile(tile) || !w.is_tile_type(tile, TileType::MP_STATION) {
        return StationID::Invalid;
    }
    w.get_station_index(tile)
}

/// `ScriptStation::IsCargoRequestValid<Tfrom, Tvia>`: the goods entry a cargo request names,
/// when each station it gives is valid, or [`STATION_INVALID`] for the origin and the next hop,
/// and the cargo is valid.
fn get_requested_goods(
    shared: &Services,
    station_id: StationID,
    from_station_id: Option<StationID>,
    via_station_id: Option<StationID>,
    cargo_type: CargoType,
) -> Option<*const GoodsEntry> {
    let st = get_valid_station(shared, station_id)?;
    for other in [from_station_id, via_station_id].into_iter().flatten() {
        if !is_valid_station(shared, other) && other != STATION_INVALID {
            return None;
        }
    }
    if !is_valid_cargo(cargo_type) {
        return None;
    }
    Some(base_station_base::goods(st, cargo_type))
}

/// `ScriptStation::CountCargoWaiting<Tfrom, Tvia>`: the cargo waiting at the station, from the
/// origin and for the next hop the request gives. A sum over packets is the original's
/// `uint16_t`, which wraps.
#[expect(unsafe_code, reason = "borrows the live entry's packets")]
pub(crate) fn count_cargo_waiting(
    shared: &Services,
    station_id: StationID,
    from_station_id: Option<StationID>,
    via_station_id: Option<StationID>,
    cargo_type: CargoType,
) -> i64 {
    let Some(goods) = get_requested_goods(
        shared,
        station_id,
        from_station_id,
        via_station_id,
        cargo_type,
    ) else {
        return -1;
    };
    // SAFETY: Null, or the live entry's list, which nothing changes during the call.
    let Some(cargo_list) = (unsafe { GoodsEntry::cargo(goods).as_ref() }) else {
        return 0;
    };
    if from_station_id.is_none() && via_station_id.is_none() {
        return i64::from(cargo_list.total_count());
    }

    let count = |sum: u16, cp: *mut crate::cargo_storage::CargoPacket| {
        // SAFETY: A live packet of the live list.
        let cp = unsafe { &*cp };
        if from_station_id.is_none_or(|from| cp.get_first_station() == from) {
            sum.wrapping_add(cp.count())
        } else {
            sum
        }
    };
    i64::from(match via_station_id {
        Some(via) => cargo_list.packets_for(via).fold(0, count),
        None => cargo_list.packets().fold(0, count),
    })
}

/// `ScriptStation::CountCargoPlanned<Tfrom, Tvia>`: the cargo planned to pass the station per
/// month, from the origin and via the next hop the request gives.
#[expect(unsafe_code, reason = "borrows the live entry's flows")]
pub(crate) fn count_cargo_planned(
    shared: &Services,
    station_id: StationID,
    from_station_id: Option<StationID>,
    via_station_id: Option<StationID>,
    cargo_type: CargoType,
) -> i64 {
    let Some(goods) = get_requested_goods(
        shared,
        station_id,
        from_station_id,
        via_station_id,
        cargo_type,
    ) else {
        return -1;
    };
    // SAFETY: Null, or the live entry's flows, which nothing changes during the call.
    let Some(flows) = (unsafe { GoodsEntry::flows(goods).as_ref() }) else {
        return 0;
    };

    i64::from(match (from_station_id, via_station_id) {
        (Some(from), Some(via)) => flows.get_flow_from_via(from, via),
        (Some(from), None) => flows.get_flow_from(from),
        (None, Some(via)) => flows.get_flow_via(via),
        (None, None) => flows.get_flow(),
    })
}

/// `ScriptStation::HasCargoRating`: the goods entry when the cargo has a rating.
fn get_rated_goods(
    shared: &Services,
    station_id: StationID,
    cargo_type: CargoType,
) -> Option<*const GoodsEntry> {
    let st = get_valid_station(shared, station_id)?;
    if !is_valid_cargo(cargo_type) {
        return None;
    }

    let goods = base_station_base::goods(st, cargo_type).cast_const();
    GoodsEntry::has_rating(goods).then_some(goods)
}

/// `ScriptStation::HasCargoRating`: check whether the given cargo at the given station a rating.
pub(crate) fn has_cargo_rating(
    shared: &Services,
    station_id: StationID,
    cargo_type: CargoType,
) -> bool {
    get_rated_goods(shared, station_id, cargo_type).is_some()
}

/// `ScriptStation::GetCargoRating`: see how high the rating is of a cargo on a station.
pub(crate) fn get_cargo_rating(
    shared: &Services,
    station_id: StationID,
    cargo_type: CargoType,
) -> i64 {
    get_rated_goods(shared, station_id, cargo_type).map_or(-1, |goods| {
        i64::from(to_percent8(u32::from(GoodsEntry::rating(goods))))
    })
}

/// `ScriptStation::GetCoverageRadius`: get the coverage radius of this type of station.
pub(crate) fn get_coverage_radius(shared: &Services, station_type: StationType) -> i64 {
    if station_type == StationType::STATION_AIRPORT {
        return -1;
    }
    if !has_exactly_one_bit(station_type.0) {
        return -1;
    }

    if !(crate::station::Ctx::from_shared(shared)
        .c
        .modified_catchment)()
    {
        return i64::from(CA_UNMODIFIED);
    }

    i64::from(match station_type {
        StationType::STATION_TRAIN => CA_TRAIN,
        StationType::STATION_TRUCK_STOP => CA_TRUCK,
        StationType::STATION_BUS_STOP => CA_BUS,
        StationType::STATION_DOCK => CA_DOCK,
        _ => CA_NONE,
    })
}

/// `ScriptStation::GetStationCoverageRadius`: get the coverage radius of this station.
pub(crate) fn get_station_coverage_radius(shared: &Services, station_id: StationID) -> i64 {
    get_valid_station(shared, station_id).map_or(-1, |st| {
        i64::from(crate::station::catchment_radius(
            st,
            &crate::station::Ctx::from_shared(shared),
        ))
    })
}

/// `ScriptStation::GetDistanceManhattanToTile`: get the manhattan distance from the tile to the
/// `ScriptStation::GetLocation()` of the station.
pub(crate) fn get_distance_manhattan_to_tile(
    s: &script_host::Services,
    station_id: StationID,
    tile: TileIndex,
) -> i64 {
    get_valid_station(s.command.shared, station_id).map_or(-1, |st| {
        distance_manhattan(&script_host::world(s), tile, base_station_base::xy(st))
    })
}

/// `ScriptStation::GetDistanceSquareToTile`: get the square distance from the tile to the
/// `ScriptStation::GetLocation()` of the station.
pub(crate) fn get_distance_square_to_tile(
    s: &script_host::Services,
    station_id: StationID,
    tile: TileIndex,
) -> i64 {
    get_valid_station(s.command.shared, station_id).map_or(-1, |st| {
        distance_square(&script_host::world(s), tile, base_station_base::xy(st))
    })
}

/// `ScriptStation::IsWithinTownInfluence`: find out if this station is within the rating
/// influence of a town.
pub(crate) fn is_within_town_influence(
    s: &script_host::Services,
    station_id: StationID,
    town_id: TownID,
) -> bool {
    get_valid_station(s.command.shared, station_id).is_some_and(|st| {
        script_town::is_within_town_influence(s, town_id, base_station_base::xy(st))
    })
}

/// `ScriptStation::HasStationType`: the station when any part of it is of the type.
pub(crate) fn get_station_with_type(
    shared: &Services,
    station_id: StationID,
    station_type: StationType,
) -> Option<*mut BaseStation> {
    let st = get_valid_station(shared, station_id)?;
    if !has_exactly_one_bit(station_type.0) {
        return None;
    }

    base_station_base::facilities(st)
        .any(station_type.facilities())
        .then_some(st)
}

/// `ScriptStation::HasStationType`: check if any part of the station contains a station of the
/// type `StationType`.
pub(crate) fn has_station_type(
    shared: &Services,
    station_id: StationID,
    station_type: StationType,
) -> bool {
    get_station_with_type(shared, station_id, station_type).is_some()
}

/// `ScriptStation::HasRoadType`: check if any part of the station contains a station of the type
/// `RoadType`.
pub(crate) fn has_road_type(
    s: &script_host::Services,
    station_id: StationID,
    road_type: RoadType,
) -> bool {
    let shared = s.command.shared;
    let Some(st) = get_valid_station(shared, station_id) else {
        return false;
    };
    if !script_road::is_road_type_available(shared, road_type) {
        return false;
    }

    let w = script_host::world(s);
    let road_type = script_road::game_road_type(road_type);
    [RoadStopType::Bus, RoadStopType::Truck]
        .into_iter()
        .any(|stop_type| {
            let mut rs = get_primary_road_stop(st, stop_type);
            while !rs.is_null() {
                if w.get_present_road_types(crate::road_stop::xy(rs))
                    .test(road_type)
                {
                    return true;
                }
                rs = crate::road_stop::next(rs);
            }
            false
        })
}

/// `ScriptStation::GetNearestTown`: get the town that was nearest to the given station when the
/// station was built.
pub(crate) fn get_nearest_town(shared: &Services, station_id: StationID) -> TownID {
    get_valid_station(shared, station_id).map_or(TownID::Invalid, |st| {
        crate::town::index(base_station_base::town(st))
    })
}

/// `EnforcePrecondition(false, IsValidStation(station_id))`, then `EnforcePrecondition(false,
/// HasStationType(station_id, STATION_AIRPORT))`: the station when both hold.
fn enforce_airport(shared: &Services, station_id: StationID) -> Option<*mut BaseStation> {
    let st = get_station_with_type(shared, station_id, StationType::STATION_AIRPORT);
    enforce_precondition(st.is_some());
    st
}

/// `ScriptStation::IsAirportClosed`: get the open/closed state of an airport.
pub(crate) fn is_airport_closed(shared: &Services, station_id: StationID) -> bool {
    enforce_airport(shared, station_id)
        .is_some_and(|st| Airport::blocks(st).test(AirportBlock::AirportClosed))
}

/// `ScriptStation::OpenCloseAirport`: toggle the open/closed state of an airport.
pub(crate) fn open_close_airport(
    shared: &Services,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(shared) {
        return false;
    }
    if enforce_airport(shared, station_id).is_none() {
        return false;
    }

    plan.write(&CmdOpenCloseAirport { station_id });
    true
}

// The exports below are the native `ScriptStation` facade's shims, which pass IDs, tiles and
// script enums as their base integers.

/// `ScriptStation::IsValidStation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_is_valid_station(
    s: &script_host::Services,
    station_id: u16,
) -> u8 {
    u8::from(is_valid_station(
        s.command.shared,
        StationID::from_base(station_id),
    ))
}

/// `ScriptStation::GetStationID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_id(s: &script_host::Services, tile: u32) -> u16 {
    get_station_id(s, TileIndex::from_base(tile)).base()
}

/// The four `ScriptStation::GetCargoWaiting*`: the origin and the next hop count only with
/// `has_from` and `has_via`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_cargo_waiting(
    s: &script_host::Services,
    station_id: u16,
    has_from: bool,
    from_station_id: u16,
    has_via: bool,
    via_station_id: u16,
    cargo_type: u8,
) -> i64 {
    count_cargo_waiting(
        s.command.shared,
        StationID::from_base(station_id),
        has_from.then_some(StationID::from_base(from_station_id)),
        has_via.then_some(StationID::from_base(via_station_id)),
        CargoType::from_base(cargo_type),
    )
}

/// The four `ScriptStation::GetCargoPlanned*`, as
/// [`openttd_rust_script_station_cargo_waiting`].
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_cargo_planned(
    s: &script_host::Services,
    station_id: u16,
    has_from: bool,
    from_station_id: u16,
    has_via: bool,
    via_station_id: u16,
    cargo_type: u8,
) -> i64 {
    count_cargo_planned(
        s.command.shared,
        StationID::from_base(station_id),
        has_from.then_some(StationID::from_base(from_station_id)),
        has_via.then_some(StationID::from_base(via_station_id)),
        CargoType::from_base(cargo_type),
    )
}

/// `ScriptStation::HasCargoRating`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_has_cargo_rating(
    s: &script_host::Services,
    station_id: u16,
    cargo_type: u8,
) -> u8 {
    u8::from(has_cargo_rating(
        s.command.shared,
        StationID::from_base(station_id),
        CargoType::from_base(cargo_type),
    ))
}

/// `ScriptStation::GetCargoRating`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_cargo_rating(
    s: &script_host::Services,
    station_id: u16,
    cargo_type: u8,
) -> i64 {
    get_cargo_rating(
        s.command.shared,
        StationID::from_base(station_id),
        CargoType::from_base(cargo_type),
    )
}

/// `ScriptStation::GetCoverageRadius`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_coverage_radius(
    s: &script_host::Services,
    station_type: StationType,
) -> i64 {
    get_coverage_radius(s.command.shared, station_type)
}

/// `ScriptStation::GetStationCoverageRadius`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_station_coverage_radius(
    s: &script_host::Services,
    station_id: u16,
) -> i64 {
    get_station_coverage_radius(s.command.shared, StationID::from_base(station_id))
}

/// `ScriptStation::GetDistanceManhattanToTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_distance_manhattan(
    s: &script_host::Services,
    station_id: u16,
    tile: u32,
) -> i64 {
    get_distance_manhattan_to_tile(
        s,
        StationID::from_base(station_id),
        TileIndex::from_base(tile),
    )
}

/// `ScriptStation::GetDistanceSquareToTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_distance_square(
    s: &script_host::Services,
    station_id: u16,
    tile: u32,
) -> i64 {
    get_distance_square_to_tile(
        s,
        StationID::from_base(station_id),
        TileIndex::from_base(tile),
    )
}

/// `ScriptStation::IsWithinTownInfluence`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_is_within_town_influence(
    s: &script_host::Services,
    station_id: u16,
    town_id: u16,
) -> u8 {
    u8::from(is_within_town_influence(
        s,
        StationID::from_base(station_id),
        TownID::from_base(town_id),
    ))
}

/// `ScriptStation::HasStationType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_has_station_type(
    s: &script_host::Services,
    station_id: u16,
    station_type: StationType,
) -> u8 {
    u8::from(has_station_type(
        s.command.shared,
        StationID::from_base(station_id),
        station_type,
    ))
}

/// `ScriptStation::HasRoadType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_has_road_type(
    s: &script_host::Services,
    station_id: u16,
    road_type: RoadType,
) -> u8 {
    u8::from(has_road_type(
        s,
        StationID::from_base(station_id),
        road_type,
    ))
}

/// `ScriptStation::GetNearestTown`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_nearest_town(
    s: &script_host::Services,
    station_id: u16,
) -> u16 {
    get_nearest_town(s.command.shared, StationID::from_base(station_id)).base()
}

/// `ScriptStation::IsAirportClosed`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_is_airport_closed(
    s: &script_host::Services,
    station_id: u16,
) -> u8 {
    u8::from(is_airport_closed(
        s.command.shared,
        StationID::from_base(station_id),
    ))
}

/// `ScriptStation::OpenCloseAirport`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_open_close_airport(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    station_id: u16,
) -> u8 {
    u8::from(open_close_airport(
        s.command.shared,
        StationID::from_base(station_id),
        plan,
    ))
}

#[cfg(test)]
mod tests;
