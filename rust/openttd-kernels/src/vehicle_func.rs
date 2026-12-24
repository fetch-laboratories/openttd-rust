/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared vehicle helpers from `vehicle_func.h` and `vehicle.cpp`.
//!
//! Provides `VEHICLE_PROFIT_MIN_AGE`, the custom sprite numbers, `IsCompanyBuildableVehicleType`,
//! `GetFreeUnitNumber`,
//! both `CanVehicleUseStation` overloads with `GetVehicleCannotUseStationReason`,
//! `CanBuildVehicleInfrastructure` (all `vehicle.cpp`), `GetNewVehiclePosResult`, and the loops over
//! `VehiclesOnTile` and `VehiclesNearTileXY`.
//!
//! The loops keep the native iterators' lifetime contract: a visitor may reenter owners but
//! cannot delete the current shell, and no owner reference spans a visitor.
use crate::airport::AirportFTAClassFlag;
use crate::base_station_base::{self, BaseStation};
use crate::company::CompanyRef;
use crate::company_type::CompanyID;
use crate::engine_type::{AircraftSubTypeBits, EngineID};
use crate::map_func::Map;
use crate::road::availability::{get_road_tram_type, has_any_road_types_avail, road_type_is_road};
use crate::road_type::RoadTramType;
use crate::services_assert::native_assert;
use crate::station_type::{StationFacilities, StationFacility};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_AIRPORT_NO_HELICOPTERS, STR_ERROR_AIRPORT_NO_PLANES, STR_ERROR_NO_AIRPORT,
    STR_ERROR_NO_BUS_STATION, STR_ERROR_NO_DOCK, STR_ERROR_NO_RAIL_STATION,
    STR_ERROR_NO_STOP_ARTICULATED_VEHICLE, STR_ERROR_NO_STOP_COMPATIBLE_ROAD_TYPE,
    STR_ERROR_NO_STOP_COMPATIBLE_TRAM_TYPE, STR_ERROR_NO_TRUCK_STATION,
};
use crate::tile_type::TileIndex;
use crate::vehicle::occupancy::{Near, OnTile};
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_type::VehicleType;

/// `VEHICLE_PROFIT_MIN_AGE`: only vehicles older than this have a meaningful profit.
pub const VEHICLE_PROFIT_MIN_AGE: crate::timer_game_economy::EconomyDate =
    crate::timer_game_economy::EconomyDate::from_base(
        crate::timer_game_calendar::CalendarTime::DAYS_IN_YEAR * 2,
    );

/// Special values for `Vehicle::spritenum` and `(Aircraft|Rail|Road|Ship)VehicleInfo::image_index`.
/// The unscoped native enum uses an integer; stored sprite indices are bytes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CustomVehicleSpriteNum(u32);
crate::enum_type::impl_underlying!(CustomVehicleSpriteNum, u32; to_underlying);

impl CustomVehicleSpriteNum {
    /// Vehicle sprite from `NewGRF`.
    pub const CUSTOM_VEHICLE_SPRITENUM: Self = Self(0xfd);
    /// Vehicle sprite from `NewGRF` with reverse driving direction (from
    /// articulation callback).
    pub const CUSTOM_VEHICLE_SPRITENUM_REVERSED: Self = Self(0xfe);
}

/// `GetFreeUnitNumber`: get an unused unit number for a vehicle (if allowed). Returns an unused
/// unit number for the given type of vehicle if it is allowed to build one, else `UINT16_MAX`.
pub(crate) fn get_free_unit_number(s: &crate::services::Services, r#type: VehicleType) -> u16 {
    /* Check whether it is allowed to build another vehicle. */
    let settings = s.settings();
    let max_veh = match r#type {
        VehicleType::VEH_TRAIN => settings.max_trains(),
        VehicleType::VEH_ROAD => settings.max_roadveh(),
        VehicleType::VEH_SHIP => settings.max_ships(),
        VehicleType::VEH_AIRCRAFT => settings.max_aircraft(),
        _ => crate::services_assert::not_reached(),
    };

    let c = CompanyRef::get(s, CompanyID::from_base((s.current_company)()));
    if c.group_all(r#type).num_vehicle() >= max_veh {
        return u16::MAX; // Currently already at the limit, no room to make a new one.
    }

    c.freeunits(r#type).next_id()
}

/// `CanVehicleUseStation(EngineID, const Station *)`: can this station be used
/// by the given engine type?
///
/// For road vehicles the vehicle is needed to determine whether it can use the
/// station. This function returns true for road vehicles when at least one of
/// the facilities is available.
pub(crate) fn can_engine_use_station(
    engine_type: EngineID,
    st: *const BaseStation,
    s: &crate::newgrf_airport::Services,
) -> bool {
    let e = crate::engine_capabilities::get_if_valid(s.capabilities(), engine_type);
    native_assert!(e.is_some());
    // The original dereferences the engine past its assertion.
    let e = e.map_or(std::ptr::null(), |e| e.0.as_ptr().cast_const());

    match EngineRef::of(e).r#type() {
        VehicleType::VEH_TRAIN => base_station_base::facilities(st).test(StationFacility::Train),

        VehicleType::VEH_ROAD => {
            // For road vehicles we need the vehicle to know whether it can actually
            // use the station, but if it doesn't have facilities for RVs it is
            // certainly not possible that the station can be used.
            base_station_base::facilities(st).any(
                StationFacilities::from_element(StationFacility::BusStop)
                    .with(StationFacilities::from_element(StationFacility::TruckStop)),
            )
        }

        VehicleType::VEH_SHIP => base_station_base::facilities(st).test(StationFacility::Dock),

        VehicleType::VEH_AIRCRAFT => {
            base_station_base::facilities(st).test(StationFacility::Airport) && {
                // `GetFTA()`, then the flag the engine selects, then its test.
                let fta = crate::station_base::station_airport_get_fta(st.cast_mut(), s);
                let flag = if EngineRef::of(e).aircraft_veh_info().subtype()
                    & AircraftSubTypeBits::AIR_CTOL.to_underlying()
                    != 0
                {
                    AirportFTAClassFlag::Airplanes
                } else {
                    AirportFTAClassFlag::Helicopters
                };
                s.aircraft().airport_flags(fta).test(flag)
            }
        }

        _ => false,
    }
}

/// `CanVehicleUseStation(const Vehicle *, const Station *)`: can this station be
/// used by the given vehicle?
pub(crate) fn can_vehicle_use_station(
    v: VehicleRef,
    st: *const BaseStation,
    s: &crate::newgrf_airport::Services,
) -> bool {
    if v.r#type() == VehicleType::VEH_ROAD {
        return !crate::road_stop::primary_for_vehicle(s.shared(), st.cast_mut(), v).is_null();
    }

    can_engine_use_station(v.engine_type(), st, s)
}

/// `GetVehicleCannotUseStationReason`: get reason string why this station can't be used by the
/// given vehicle. Returns the string explaining why the vehicle cannot use the station.
pub(crate) fn get_vehicle_cannot_use_station_reason(
    v: VehicleRef,
    st: *const BaseStation,
    s: &crate::newgrf_airport::Services,
) -> StringID {
    match v.r#type() {
        VehicleType::VEH_TRAIN => STR_ERROR_NO_RAIL_STATION,

        VehicleType::VEH_ROAD => {
            let mut rs = crate::road_stop::primary_road_stop(
                s.shared(),
                st.cast_mut(),
                !crate::road_stop::is_bus(v),
            );

            let mut err = if crate::road_stop::is_bus(v) {
                STR_ERROR_NO_BUS_STATION
            } else {
                STR_ERROR_NO_TRUCK_STATION
            };

            let world = crate::map_func::World::new(s.shared());
            while !rs.is_null() {
                let xy = crate::road_stop::xy(rs);
                rs = crate::road_stop::next(rs);
                /* Articulated vehicles cannot use bay road stops, only drive-through. Make sure the vehicle can actually use this bay stop */
                if world.has_tile_any_road_type(xy, v.compatible_roadtypes())
                    && world.is_bay_road_stop_tile(xy)
                    && v.has_articulated_part()
                {
                    err = STR_ERROR_NO_STOP_ARTICULATED_VEHICLE;
                    continue;
                }

                /* Bay stop errors take precedence, but otherwise the vehicle may not be compatible with the roadtype/tramtype of this station tile.
                 * We give bay stop errors precedence because they are usually a bus sent to a tram station or vice versa. */
                if !world.has_tile_any_road_type(xy, v.compatible_roadtypes())
                    && err != STR_ERROR_NO_STOP_ARTICULATED_VEHICLE
                {
                    err = if road_type_is_road(v.roadtype()) {
                        STR_ERROR_NO_STOP_COMPATIBLE_ROAD_TYPE
                    } else {
                        STR_ERROR_NO_STOP_COMPATIBLE_TRAM_TYPE
                    };
                }
            }

            err
        }

        VehicleType::VEH_SHIP => STR_ERROR_NO_DOCK,

        VehicleType::VEH_AIRCRAFT => {
            if !base_station_base::facilities(st).test(StationFacility::Airport) {
                return STR_ERROR_NO_AIRPORT;
            }
            if v.get_engine(s.capabilities()).aircraft_veh_info().subtype()
                & AircraftSubTypeBits::AIR_CTOL.to_underlying()
                != 0
            {
                STR_ERROR_AIRPORT_NO_PLANES
            } else {
                STR_ERROR_AIRPORT_NO_HELICOPTERS
            }
        }

        _ => StringID::INVALID_STRING_ID,
    }
}

/// `CanBuildVehicleInfrastructure`: check whether we can build infrastructure for the given
/// vehicle type. This to disable building stations etc. when you are not allowed/able to have
/// the vehicle type yet. `type` is the vehicle type to check this for and `subtype` the
/// `RoadTramType` of a road vehicle. Returns true if there is any reason why you may build the
/// infrastructure for the given vehicle type.
pub(crate) fn can_build_vehicle_infrastructure(
    r#type: VehicleType,
    subtype: RoadTramType,
    shared: &crate::services::Services,
) -> bool {
    native_assert!(is_company_buildable_vehicle_type(r#type));

    let availability = crate::type_availability::services(shared);
    let local_company = CompanyID::from_base((shared.local_company)());
    if CompanyRef::get_if_valid(availability.identity(), local_company).is_none() {
        return false;
    }

    let settings = shared.settings();
    let max = match r#type {
        VehicleType::VEH_TRAIN => {
            if !crate::rail::has_any_rail_types_avail(availability, local_company) {
                return false;
            }
            settings.max_trains()
        }
        VehicleType::VEH_ROAD => {
            if !has_any_road_types_avail(availability, local_company, subtype) {
                return false;
            }
            settings.max_roadveh()
        }
        VehicleType::VEH_SHIP => settings.max_ships(),
        VehicleType::VEH_AIRCRAFT => settings.max_aircraft(),
        _ => crate::services_assert::not_reached(),
    };

    /* We can build vehicle infrastructure when we may build the vehicle type */
    if max > 0 {
        /* Can we actually build the vehicle type? */
        for e in crate::engine_capabilities::iterate_type(availability.capabilities(), r#type) {
            if r#type == VehicleType::VEH_ROAD
                && get_road_tram_type(e.road_veh_info().roadtype()) != subtype
            {
                continue;
            }
            if e.company_avail().test(local_company) {
                return true;
            }
        }
        return false;
    }

    /* We should be able to build infrastructure when we have the actual vehicle type */
    for v in crate::vehicle_base::vehicles(shared) {
        if v.r#type() == VehicleType::VEH_ROAD && get_road_tram_type(v.roadtype()) != subtype {
            continue;
        }
        if v.owner() == local_company && v.r#type() == r#type {
            return true;
        }
    }

    false
}

/// [`can_build_vehicle_infrastructure`] for the toolbar windows.
///
/// # Safety
/// `shared` is the process-lifetime shared table.
#[expect(
    unsafe_code,
    reason = "exports an unmangled C ABI symbol over the process-lifetime table"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_can_build_vehicle_infrastructure(
    r#type: VehicleType,
    subtype: RoadTramType,
    shared: *const crate::services::Services,
) -> u8 {
    // SAFETY: The caller's process-lifetime table.
    u8::from(can_build_vehicle_infrastructure(r#type, subtype, unsafe {
        &*shared
    }))
}

/// `IsCompanyBuildableVehicleType`: is the given vehicle type buildable by a company?
#[must_use]
pub fn is_company_buildable_vehicle_type(kind: VehicleType) -> bool {
    kind < VehicleType::VEH_COMPANY_END
}

/// `CountVehiclesInChain`: count the number of vehicles in a chain.
pub(crate) fn count_vehicles_in_chain(v: VehicleRef) -> u32 {
    let mut count = 0_u32;
    let mut v = Some(v);
    while let Some(u) = v {
        count += 1;
        v = u.next();
    }
    count
}

/// Position information of a vehicle after it moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GetNewVehiclePosResult {
    /// x position of the vehicle after moving.
    pub x: i32,
    /// y position of the vehicle after moving.
    pub y: i32,
    /// Current tile of the vehicle.
    pub old_tile: TileIndex,
    /// Tile of the vehicle after moving.
    pub new_tile: TileIndex,
}

/// `for (Vehicle *v : VehiclesOnTile(tile))`: iterate over all vehicles on a tile.
/// The order is non-deterministic. You have to make sure, that your processing is not order
/// dependant.
#[inline]
pub(crate) fn vehicles_on_tile(map: Map, tile: TileIndex, mut visit: impl FnMut(VehicleRef)) {
    has_vehicle_on_tile(map, tile, |v| {
        visit(v);
        false
    });
}

/// `HasVehicleOnTile`: loop over vehicles on a tile, and check whether a predicate is true
/// for any of them.
#[allow(unsafe_code)]
#[inline]
pub(crate) fn has_vehicle_on_tile(
    map: Map,
    tile: TileIndex,
    mut predicate: impl FnMut(VehicleRef) -> bool,
) -> bool {
    let mut it = OnTile::new(map, tile);
    while let Some(v) = it.get() {
        if predicate(v) {
            return true;
        }
        // SAFETY: The module's iterator contract: a predicate deletes no vehicle.
        unsafe { it.advance() };
    }
    false
}

/// `for (Vehicle *v : VehiclesNearTileXY(x, y, max_dist))`: iterate over all vehicles near a
/// given world coordinate.
/// This only works for vehicles with proper `Vehicle::Tile`, so only ground vehicles outside
/// wormholes. The order is non-deterministic. You have to make sure, that your processing is
/// not order dependant.
#[inline]
pub(crate) fn vehicles_near_tile_xy(
    x: i32,
    y: i32,
    max_dist: u32,
    mut visit: impl FnMut(VehicleRef),
) {
    has_vehicle_near_tile_xy(x, y, max_dist, |v| {
        visit(v);
        false
    });
}

/// `HasVehicleNearTileXY`: loop over vehicles near a given world coordinate, and check
/// whether a predicate is true for any of them.
/// This only works for vehicles with proper `Vehicle::Tile`, so only ground vehicles outside
/// wormholes.
#[allow(unsafe_code)]
#[inline]
pub(crate) fn has_vehicle_near_tile_xy(
    x: i32,
    y: i32,
    max_dist: u32,
    mut predicate: impl FnMut(VehicleRef) -> bool,
) -> bool {
    let mut it = Near::new(x, y, max_dist);
    while let Some(v) = it.get() {
        if predicate(v) {
            return true;
        }
        // SAFETY: The module's iterator contract: a predicate deletes no vehicle.
        unsafe { it.advance() };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_type::SettingAddresses;
    use crate::test_kit::{TestCompanies, company_identity, install_company_identity, leak};

    /// `GetFreeUnitNumber`: each type has its own limit, count and numbers. A company below the
    /// limit gets its lowest free number and one at the limit `UINT16_MAX`, though a number is
    /// free; neither reserves a number.
    #[test]
    fn free_unit_number_stops_at_the_types_limit() {
        extern "C" fn current_company() -> u8 {
            1
        }
        let mut companies = TestCompanies::new();
        let c = companies.add(CompanyID::from_base(1), |_| {});
        let _identity =
            install_company_identity(companies.identity(&crate::test_tables::COMPANY_IDENTITY));
        let limits = [2_u16, 3, 4, 5];
        let shared = crate::services::Services {
            company_identity,
            current_company,
            settings: leak(SettingAddresses {
                max_trains: &raw const limits[0],
                max_roadveh: &raw const limits[1],
                max_ships: &raw const limits[2],
                max_aircraft: &raw const limits[3],
                ..SettingAddresses::NULL
            }),
            ..crate::test_tables::SHARED
        };
        let types = [
            VehicleType::VEH_TRAIN,
            VehicleType::VEH_ROAD,
            VehicleType::VEH_SHIP,
            VehicleType::VEH_AIRCRAFT,
        ];
        for (r#type, limit) in types.into_iter().zip(limits) {
            c.freeunits(r#type).use_id(1);
            c.group_all(r#type).set_num_vehicle(limit - 1);
            assert_eq!(get_free_unit_number(&shared, r#type), 2);
            assert_eq!(c.freeunits(r#type).next_id(), 2);
            c.group_all(r#type).set_num_vehicle(limit);
            assert_eq!(get_free_unit_number(&shared, r#type), u16::MAX);
            assert_eq!(c.freeunits(r#type).next_id(), 2);
        }
    }
}
