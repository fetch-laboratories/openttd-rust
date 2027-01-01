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
use crate::company_func::current_company;
use crate::company_type::CompanyID;
use crate::engine_type::{AircraftSubTypeBits, EngineID};
use crate::map_func::Map;
use crate::road::availability::{get_road_tram_type, has_any_road_types_avail, road_type_is_road};
use crate::road_type::RoadTramType;
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::station_type::{StationFacilities, StationFacility};
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_ERROR_AIRPORT_NO_HELICOPTERS, STR_ERROR_AIRPORT_NO_PLANES,
    STR_ERROR_CAN_T_AUTOREPLACE_AIRCRAFT, STR_ERROR_CAN_T_AUTOREPLACE_ROAD_VEHICLE,
    STR_ERROR_CAN_T_AUTOREPLACE_SHIP, STR_ERROR_CAN_T_AUTOREPLACE_TRAIN,
    STR_ERROR_CAN_T_SELL_AIRCRAFT, STR_ERROR_CAN_T_SELL_ALL_AIRCRAFT,
    STR_ERROR_CAN_T_SELL_ALL_ROAD_VEHICLE, STR_ERROR_CAN_T_SELL_ALL_SHIP,
    STR_ERROR_CAN_T_SELL_ALL_TRAIN, STR_ERROR_CAN_T_SELL_ROAD_VEHICLE, STR_ERROR_CAN_T_SELL_SHIP,
    STR_ERROR_CAN_T_SELL_TRAIN, STR_ERROR_CAN_T_SEND_AIRCRAFT_TO_HANGAR,
    STR_ERROR_CAN_T_SEND_ROAD_VEHICLE_TO_DEPOT, STR_ERROR_CAN_T_SEND_SHIP_TO_DEPOT,
    STR_ERROR_CAN_T_SEND_TRAIN_TO_DEPOT, STR_ERROR_NO_AIRPORT, STR_ERROR_NO_BUS_STATION,
    STR_ERROR_NO_DOCK, STR_ERROR_NO_RAIL_STATION, STR_ERROR_NO_STOP_ARTICULATED_VEHICLE,
    STR_ERROR_NO_STOP_COMPATIBLE_ROAD_TYPE, STR_ERROR_NO_STOP_COMPATIBLE_TRAM_TYPE,
    STR_ERROR_NO_TRUCK_STATION,
};
use crate::tile_type::TileIndex;
use crate::vehicle::occupancy::{Near, OnTile};
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_type::VehicleType;
use std::ops::ControlFlow;

/// `VEHICLE_PROFIT_MIN_AGE`: only vehicles older than this have a meaningful profit.
pub const VEHICLE_PROFIT_MIN_AGE: crate::timer_game_economy::EconomyDate =
    crate::timer_game_economy::EconomyDate::from_base(
        crate::timer_game_calendar::CalendarTime::DAYS_IN_YEAR * 2,
    );

/// `VEHICLE_PROFIT_THRESHOLD`: threshold for a vehicle to be considered making good profit.
pub const VEHICLE_PROFIT_THRESHOLD: i64 = 10000;

/// `_veh_sell_msg_table`: the error messages when selling a vehicle fails.
const VEH_SELL_MSG_TABLE: [StringID; 4] = [
    STR_ERROR_CAN_T_SELL_TRAIN,
    STR_ERROR_CAN_T_SELL_ROAD_VEHICLE,
    STR_ERROR_CAN_T_SELL_SHIP,
    STR_ERROR_CAN_T_SELL_AIRCRAFT,
];

/// `_veh_sell_all_msg_table`: the error messages when selling all vehicles in a depot fails.
const VEH_SELL_ALL_MSG_TABLE: [StringID; 4] = [
    STR_ERROR_CAN_T_SELL_ALL_TRAIN,
    STR_ERROR_CAN_T_SELL_ALL_ROAD_VEHICLE,
    STR_ERROR_CAN_T_SELL_ALL_SHIP,
    STR_ERROR_CAN_T_SELL_ALL_AIRCRAFT,
];

/// `_veh_autoreplace_msg_table`: the error messages when autoreplacing vehicles in a depot fails.
const VEH_AUTOREPLACE_MSG_TABLE: [StringID; 4] = [
    STR_ERROR_CAN_T_AUTOREPLACE_TRAIN,
    STR_ERROR_CAN_T_AUTOREPLACE_ROAD_VEHICLE,
    STR_ERROR_CAN_T_AUTOREPLACE_SHIP,
    STR_ERROR_CAN_T_AUTOREPLACE_AIRCRAFT,
];

/// `_send_to_depot_msg_table`: the error messages of a vehicle that cannot be sent to a depot.
const SEND_TO_DEPOT_MSG_TABLE: [StringID; 4] = [
    STR_ERROR_CAN_T_SEND_TRAIN_TO_DEPOT,
    STR_ERROR_CAN_T_SEND_ROAD_VEHICLE_TO_DEPOT,
    STR_ERROR_CAN_T_SEND_SHIP_TO_DEPOT,
    STR_ERROR_CAN_T_SEND_AIRCRAFT_TO_HANGAR,
];

/// `GetCmdSellVehMsg`: the error message for selling a vehicle of the given type.
#[must_use]
pub fn get_cmd_sell_veh_msg(r#type: VehicleType) -> StringID {
    VEH_SELL_MSG_TABLE[usize::from(r#type.to_underlying())]
}

/// `GetCmdSellAllVehMsg`: the error message for selling all vehicles of the given type.
#[must_use]
pub fn get_cmd_sell_all_veh_msg(r#type: VehicleType) -> StringID {
    VEH_SELL_ALL_MSG_TABLE[usize::from(r#type.to_underlying())]
}

/// `GetCmdAutoreplaceVehMsg`: the error message for autoreplacing vehicles of the given type.
#[must_use]
pub fn get_cmd_autoreplace_veh_msg(r#type: VehicleType) -> StringID {
    VEH_AUTOREPLACE_MSG_TABLE[usize::from(r#type.to_underlying())]
}

/// `GetCmdSendToDepotMsg`: the error message for the vehicle type.
#[must_use]
pub fn get_cmd_send_to_depot_msg(r#type: VehicleType) -> StringID {
    SEND_TO_DEPOT_MSG_TABLE[usize::from(r#type.to_underlying())]
}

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

/// `IsCustomVehicleSpriteNum`.
#[must_use]
pub fn is_custom_vehicle_sprite_num(spritenum: u8) -> bool {
    u32::from(spritenum) >= CustomVehicleSpriteNum::CUSTOM_VEHICLE_SPRITENUM.to_underlying()
}

/// `VehiclesHaveSameEngineList`: checks if two vehicle chains have the same list of engines.
#[must_use]
pub fn vehicles_have_same_engine_list(v1: VehicleRef, v2: VehicleRef) -> bool {
    let mut v1 = Some(v1);
    let mut v2 = Some(v2);
    loop {
        match (v1, v2) {
            (None, None) => return true,
            (None, Some(_)) | (Some(_), None) => return false,
            (Some(a), Some(b)) => {
                if a.engine_type() != b.engine_type() {
                    return false;
                }
                v1 = a.next_vehicle();
                v2 = b.next_vehicle();
            }
        }
    }
}

/// `VehiclesHaveSameOrderList`: checks if two vehicles have the same list of orders.
#[must_use]
pub fn vehicles_have_same_order_list(v1: VehicleRef, v2: VehicleRef) -> bool {
    let orders1 = crate::orders::order_list(v1);
    let orders2 = crate::orders::order_list(v2);
    let len1 = orders1.map_or(0, crate::orders::OrderListRef::len);
    let len2 = orders2.map_or(0, crate::orders::OrderListRef::len);
    if len1 != len2 {
        return false;
    }
    let (Some(o1), Some(o2)) = (orders1, orders2) else {
        return true;
    };
    (0..len1).all(|i| o1.order(i).view().equals(o2.order(i).view()))
}

/// `GetFreeUnitNumber`: get an unused unit number for a vehicle (if allowed). Returns an unused
/// unit number for the given type of vehicle if it is allowed to build one, else `UINT16_MAX`.
pub(crate) fn get_free_unit_number(s: &crate::services::Services, r#type: VehicleType) -> u16 {
    /* Check whether it is allowed to build another vehicle. */
    let settings = settings_game();
    let max_veh = match r#type {
        VehicleType::VEH_TRAIN => settings.vehicle.max_trains.get(),
        VehicleType::VEH_ROAD => settings.vehicle.max_roadveh.get(),
        VehicleType::VEH_SHIP => settings.vehicle.max_ships.get(),
        VehicleType::VEH_AIRCRAFT => settings.vehicle.max_aircraft.get(),
        _ => crate::services_assert::not_reached(),
    };

    let c = CompanyRef::get(s, current_company());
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
///
/// # Panics
/// There is no such engine, or an airport has no state machine.
#[must_use]
pub fn can_engine_use_station(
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
                let fta = crate::station_base::station_airport_get_fta(st);
                let flag = if EngineRef::of(e).aircraft_veh_info().subtype()
                    & AircraftSubTypeBits::AIR_CTOL.to_underlying()
                    != 0
                {
                    AirportFTAClassFlag::Airplanes
                } else {
                    AirportFTAClassFlag::Helicopters
                };
                fta.expect("an airport has a state machine")
                    .flags
                    .test(flag)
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

/// `CanVehicleUseStation(const Vehicle *, const Station *)` for GUI callers taking a live
/// [`crate::station_ref::StationRef`].
#[must_use]
pub fn vehicle_can_use_station(v: VehicleRef, st: crate::station_ref::StationRef) -> bool {
    can_vehicle_use_station(v, st.0, crate::newgrf_airport::runtime())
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
            let mut rs = crate::station_base::get_primary_road_stop(
                st,
                if crate::road_stop::is_bus(v) {
                    crate::station_type::RoadStopType::Bus
                } else {
                    crate::station_type::RoadStopType::Truck
                },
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
/// vehicle type.
///
/// This is to disable building stations etc. when you are not allowed/able to have
/// the vehicle type yet. `type` is the vehicle type to check this for and `subtype` the
/// `RoadTramType` of a road vehicle. Returns true if there is any reason why you may build the
/// infrastructure for the given vehicle type.
#[must_use]
pub fn can_build_vehicle_infrastructure(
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

    let settings = settings_game();
    let max = match r#type {
        VehicleType::VEH_TRAIN => {
            if !crate::rail::has_any_rail_types_avail(availability, local_company) {
                return false;
            }
            settings.vehicle.max_trains.get()
        }
        VehicleType::VEH_ROAD => {
            if !has_any_road_types_avail(availability, local_company, subtype) {
                return false;
            }
            settings.vehicle.max_roadveh.get()
        }
        VehicleType::VEH_SHIP => settings.vehicle.max_ships.get(),
        VehicleType::VEH_AIRCRAFT => settings.vehicle.max_aircraft.get(),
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

/// [`vehicles_on_tile`], for a loop that the original may leave early: `visit` breaks it.
pub(crate) fn try_vehicles_on_tile(
    map: Map,
    tile: TileIndex,
    mut visit: impl FnMut(VehicleRef) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if has_vehicle_on_tile(map, tile, |v| visit(v).is_break()) {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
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
    use crate::test_kit::{TestCompanies, company_identity, install_company_identity, leak};
    use crate::vehicle::lifecycle::tests::tables;

    /// `GetFreeUnitNumber`: each type has its own limit, count and numbers. A company below the
    /// limit gets its lowest free number and one at the limit `UINT16_MAX`, though a number is
    /// free; neither reserves a number.
    #[test]
    fn free_unit_number_stops_at_the_types_limit() {
        crate::company_func::set_current_company(CompanyID::from_base(1));
        let mut companies = TestCompanies::new();
        let c = companies.add(CompanyID::from_base(1), |_| {});
        let _identity =
            install_company_identity(companies.identity(&crate::test_tables::COMPANY_IDENTITY));
        let limits = [2_u16, 3, 4, 5];
        settings_game().vehicle.max_trains.set(limits[0]);
        settings_game().vehicle.max_roadveh.set(limits[1]);
        settings_game().vehicle.max_ships.set(limits[2]);
        settings_game().vehicle.max_aircraft.set(limits[3]);
        let shared = crate::services::Services {
            company_identity,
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

    thread_local! {
        static AVAILABILITY: std::cell::Cell<*const crate::type_availability::Services> =
            const { std::cell::Cell::new(std::ptr::null()) };
        static ALL: std::cell::RefCell<crate::test_kit::TestVehicles> =
            std::cell::RefCell::new(crate::test_kit::TestVehicles::new());
        static NEWGRF: std::cell::Cell<*const crate::newgrf_vehicle::Services> =
            const { std::cell::Cell::new(std::ptr::null()) };
    }
    fn newgrf() -> *const crate::newgrf_vehicle::Services {
        NEWGRF.get()
    }
    extern "C" fn availability() -> *const crate::type_availability::Services {
        AVAILABILITY.get()
    }
    extern "C" fn company_one() -> u8 {
        1
    }
    extern "C" fn failed(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        panic!("a native assertion failed");
    }
    /// Classify road type 1 as the one tram type, in the isolated child's own masks.
    #[expect(
        unsafe_code,
        reason = "stores to the process-wide classification masks"
    )]
    fn classify_road_types() {
        // SAFETY: The isolated child's own masks.
        unsafe {
            crate::type_registry::openttd_rust_road_mask().write(0b01);
            crate::type_registry::openttd_rust_tram_mask().write(0b10);
        }
    }
    const ROAD: crate::road_type::RoadType = crate::road_type::RoadType::ROADTYPE_ROAD;
    const TRAM: crate::road_type::RoadType = crate::road_type::RoadType::ROADTYPE_TRAM;
    /// A leaked road vehicle, bus or truck, that runs on its own road type alone.
    #[expect(unsafe_code, reason = "field-sized stores into the fresh road vehicle")]
    fn road_vehicle(roadtype: crate::road_type::RoadType, cargo: u8) -> VehicleRef {
        let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            VehicleType::VEH_ROAD,
        ));
        v.set_subtype(crate::ground_vehicle::set_front_engine(0));
        v.set_cargo_type(crate::cargo_type::CargoType::from_base(cargo));
        // SAFETY: The fresh vehicle's road owner.
        unsafe {
            crate::road::set_roadtype(v.road(), roadtype);
            crate::road::set_compatible_roadtypes(
                v.road(),
                crate::road_type::RoadTypes::EMPTY.set(roadtype, true),
            );
        }
        v
    }

    /// A leaked line of stops at `tiles`.
    fn stops(tiles: &[TileIndex]) -> *mut crate::roadstop_base::RoadStop {
        tiles
            .iter()
            .rev()
            .fold(std::ptr::null_mut(), |next, &tile| {
                let stop = Box::into_raw(Box::new(crate::roadstop_base::RoadStop::new(
                    crate::station_type::RoadStopID::from_base(0),
                    tile,
                )));
                crate::road_stop::set_next(stop, next);
                stop
            })
    }

    /// `GetVehicleCannotUseStationReason` of a road vehicle: the error starts from its kind of
    /// stop, an articulated one in a bay it could drive to takes the bay error, which no later
    /// stop replaces, and any other stop it has no road for takes the road type error.
    #[test]
    fn a_road_vehicle_s_reason_is_its_first_obstacle_at_the_stops() {
        crate::services_assert::isolate_test!(isolate_test_check, failed);
        classify_road_types();
        let _cargo = tables::passengers_and_mail();
        let mut map = crate::map_func::fixture::TestMap::new(6, 6);
        // A bay and a drive-through, each of road type 0 without tram rails (63).
        let (bay, through) = (TileIndex::from_base(100), TileIndex::from_base(101));
        for (tile, gfx) in [(bay, 0), (through, 4)] {
            map.set_kind(
                tile,
                crate::tile_type::TileType::MP_STATION.to_underlying() << 4,
            );
            map.set_m5(tile, gfx);
            map.set_m6(
                tile,
                crate::station_type::StationType::Bus.to_underlying() << 3,
            );
            map.set_m4(tile, 0);
            map.set_m8(tile, 63 << 6);
        }
        let s = crate::newgrf_airport::Services::with_shared(leak(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            ..crate::test_tables::SHARED
        }));
        let (_, st) = crate::test_kit::TestStations::one(
            crate::station_type::StationID::from_base(7),
            |_| (),
        );
        let reason = |v| get_vehicle_cannot_use_station_reason(v, st, &s);

        // Without a stop of its kind.
        assert_eq!(reason(road_vehicle(ROAD, 0)), STR_ERROR_NO_BUS_STATION);
        assert_eq!(reason(road_vehicle(ROAD, 1)), STR_ERROR_NO_TRUCK_STATION);
        let articulated = |roadtype| {
            let v = road_vehicle(roadtype, 0);
            let part = road_vehicle(roadtype, 0);
            part.set_subtype(crate::ground_vehicle::set_articulated_part(0));
            tables::link(v, part);
            v
        };
        for (tiles, trucks, v, expected) in [
            // The bus stops only: a truck still has none.
            (
                &[bay][..],
                &[][..],
                road_vehicle(ROAD, 1),
                STR_ERROR_NO_TRUCK_STATION,
            ),
            (
                &[bay],
                &[],
                articulated(ROAD),
                STR_ERROR_NO_STOP_ARTICULATED_VEHICLE,
            ),
            // The road type decides before the bay for a vehicle that cannot reach it.
            (
                &[bay],
                &[],
                articulated(TRAM),
                STR_ERROR_NO_STOP_COMPATIBLE_TRAM_TYPE,
            ),
            (
                &[],
                &[through],
                road_vehicle(TRAM, 1),
                STR_ERROR_NO_STOP_COMPATIBLE_TRAM_TYPE,
            ),
            // A stop the vehicle could use leaves the first error.
            (&[through], &[], articulated(ROAD), STR_ERROR_NO_BUS_STATION),
        ] {
            base_station_base::set_bus_stops(st, stops(tiles));
            base_station_base::set_truck_stops(st, stops(trucks));
            assert_eq!(reason(v), expected, "{tiles:?} {trucks:?}");
        }
        // The road type error of a road vehicle: the tiles now carry road type 2.
        map.set_m4(through, 2);
        base_station_base::set_bus_stops(st, stops(&[through]));
        assert_eq!(
            reason(road_vehicle(ROAD, 0)),
            STR_ERROR_NO_STOP_COMPATIBLE_ROAD_TYPE
        );
        // The bay error stays over a later stop's road type error.
        base_station_base::set_bus_stops(st, stops(&[bay, through]));
        assert_eq!(
            reason(articulated(ROAD)),
            STR_ERROR_NO_STOP_ARTICULATED_VEHICLE
        );
    }

    /// `GetVehicleCannotUseStationReason` of the other types: an aircraft's tells a missing
    /// airport from one its kind cannot use.
    #[test]
    fn the_other_types_have_one_reason_and_an_aircraft_three() {
        let mut engine = Box::new(crate::engine::Lifecycle::default());
        engine.r#type = VehicleType::VEH_AIRCRAFT;
        engine.vehicle_info_type = VehicleType::VEH_AIRCRAFT;
        engine.vehicle_info = crate::engine::records::VehicleInfo {
            aircraft: crate::engine::records::AircraftVehicleInfo::default(),
        };
        let engine = Box::into_raw(engine);
        let shared = &crate::test_tables::SHARED;
        NEWGRF.set(leak(crate::newgrf_vehicle::TEST_TABLE.with_capabilities(
            leak(
                crate::engine_capabilities::test_table_with_shared(shared).with_pool(
                    crate::test_kit::TestEngines::one(EngineID::from_base(0), engine),
                ),
            ),
        )));
        let mut s = crate::newgrf_airport::Services::with_shared(shared);
        s.vehicles = leak(crate::vehicle::VehicleServices {
            newgrf: newgrf(),
            ..crate::test_tables::VEHICLE
        });
        let (_, st) = crate::test_kit::TestStations::one(
            crate::station_type::StationID::from_base(7),
            |_| (),
        );
        let reason = |v| get_vehicle_cannot_use_station_reason(v, st, &s);
        let of = |kind| {
            let v = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
                std::ptr::null_mut(),
                kind,
            ));
            v.set_engine_type(EngineID::from_base(0));
            v
        };

        assert_eq!(
            reason(of(VehicleType::VEH_TRAIN)),
            STR_ERROR_NO_RAIL_STATION
        );
        assert_eq!(reason(of(VehicleType::VEH_SHIP)), STR_ERROR_NO_DOCK);
        assert_eq!(
            reason(of(VehicleType::VEH_EFFECT)),
            StringID::INVALID_STRING_ID
        );

        let plane = of(VehicleType::VEH_AIRCRAFT);
        let avi = crate::vehicle::EngineRef::of(engine).aircraft_veh_info();
        avi.set_subtype(AircraftSubTypeBits::AIR_CTOL.to_underlying());
        assert_eq!(reason(plane), STR_ERROR_NO_AIRPORT);
        base_station_base::set_facilities(
            st,
            StationFacilities::from_element(StationFacility::Airport),
        );
        assert_eq!(reason(plane), STR_ERROR_AIRPORT_NO_PLANES);
        avi.set_subtype(0);
        assert_eq!(reason(plane), STR_ERROR_AIRPORT_NO_HELICOPTERS);
    }

    /// `CanBuildVehicleInfrastructure`: a type the company may build needs an available engine,
    /// of the road or tram asked for; with a zero limit a vehicle of the company serves instead.
    #[test]
    fn infrastructure_needs_an_available_engine_or_with_a_zero_limit_a_vehicle() {
        crate::services_assert::isolate_test!(isolate_test_check, failed);
        classify_road_types();
        let company = CompanyID::from_base(1);
        let companies = TestCompanies::new().leak();
        let identity = companies.identity(&crate::test_tables::COMPANY_IDENTITY);
        let mut engines = crate::test_kit::TestEngines::new();
        let mut engine = |id, kind| {
            let mut record = crate::engine::Lifecycle::default();
            record.r#type = kind;
            record.vehicle_info_type = kind;
            record.vehicle_info = if kind == VehicleType::VEH_ROAD {
                crate::engine::records::VehicleInfo {
                    road: crate::engine::records::RoadVehicleInfo::default(),
                }
            } else {
                crate::engine::records::VehicleInfo {
                    ship: crate::engine::records::ShipVehicleInfo::default(),
                }
            };
            engines.add(EngineID::from_base(id), record)
        };
        let ship = engine(0, VehicleType::VEH_SHIP);
        let tram = engine(1, VehicleType::VEH_ROAD);
        tram.road_veh_info().set_roadtype(TRAM);
        let limits = &settings_game().vehicle;
        let set_limits = |max| {
            limits.max_trains.set(max);
            limits.max_roadveh.set(max);
            limits.max_ships.set(max);
            limits.max_aircraft.set(max);
        };
        let shared = leak(crate::services::Services {
            local_company: company_one,
            type_availability: availability,
            vehicle_pool: ALL.with_borrow(crate::test_kit::TestVehicles::slot),
            ..crate::test_tables::SHARED
        });
        AVAILABILITY.set(leak(crate::type_availability::Services {
            capabilities: leak(
                crate::engine_capabilities::test_table_with_shared(shared)
                    .with_pool(engines.slot()),
            ),
            identity,
            ..crate::test_tables::TYPE_AVAILABILITY
        }));
        let can = |kind, rtt| can_build_vehicle_infrastructure(kind, rtt, shared);
        let ships = || can(VehicleType::VEH_SHIP, RoadTramType::RTT_ROAD);
        let roads = || {
            [RoadTramType::RTT_ROAD, RoadTramType::RTT_TRAM]
                .map(|rtt| can(VehicleType::VEH_ROAD, rtt))
        };
        let available = |e: crate::vehicle::EngineRef| {
            e.set_company_avail(*crate::company_type::CompanyMask::default().set(company));
        };

        // A spectator has no company.
        set_limits(5);
        available(ship);
        assert!(!ships());
        let c = companies.add(company, |_| {});
        ship.set_company_avail(crate::company_type::CompanyMask::default());
        assert!(!ships());
        available(ship);
        assert!(ships());

        // The road type must be available before an engine of it counts, and a tram engine
        // allows no road.
        available(tram);
        assert_eq!(roads(), [false, false]);
        c.set_avail_roadtypes(crate::road_type::RoadTypes::from_base(0b11));
        assert_eq!(roads(), [false, true]);
        assert!(!can(VehicleType::VEH_TRAIN, RoadTramType::RTT_ROAD));

        // With a zero limit the engines do not count; a vehicle of the company does.
        set_limits(0);
        assert!(!ships());
        assert_eq!(roads(), [false, false]);
        let owned = VehicleRef::of(crate::vehicle_base::VehicleRecord::new(
            std::ptr::null_mut(),
            VehicleType::VEH_SHIP,
        ));
        let truck = road_vehicle(ROAD, 0);
        tables::set_index(owned, crate::vehicle_type::VehicleID::from_base(1));
        tables::set_index(truck, crate::vehicle_type::VehicleID::from_base(2));
        ALL.with_borrow_mut(|all| [owned, truck].map(|v| all.put(v)));
        owned.set_owner(CompanyID::from_base(2));
        truck.set_owner(company);
        assert!(!ships());
        owned.set_owner(company);
        assert!(ships());
        assert_eq!(roads(), [true, false]);
    }
}
