/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build engines (`script_engine.cpp`): validity, the engine queries
//! and the preconditions of the two command wrappers.
//!
//! Each entry resolves its engine once, through [`get_valid_engine`]: the original's repeated
//! `IsValidEngine` and `GetVehicleType` calls have no write between them. A record a lookup
//! returns is live under [`EngineRef`]'s contract, and the caller holds the game-state mutex.
//!
//! [`cargo_type_of`], [`capacity_of`], [`max_speed_of`] and [`vehicle_type_of`] are the bodies
//! `ScriptEventEnginePreview` writes out a second time; each class keeps its own validity
//! check and invalid value.

use crate::base_bitset_type::get_nth_set_bit;
use crate::cargo_type::{CargoArray, CargoType};
use crate::cargotype::{CargoClass, CargoClasses};
use crate::company::CompanyRef;
use crate::engine::{self, CmdEngineCtrl};
use crate::engine_capabilities::{
    self, Services as Capabilities, get_capacity_of_articulated_parts,
    get_union_of_articulated_refit_masks,
};
use crate::engine_type::EngineID;
use crate::rail_type::RailType as GameRailType;
use crate::script_airport::PlaneType;
use crate::script_cargo::{has_cargo_class, is_valid_cargo};
use crate::script_company::{CompanyID, from_script_company_id, resolve_company_id};
use crate::script_companymode;
use crate::script_date::Date;
use crate::script_error::{
    enforce_deity_mode, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_object::CommandPlan;
use crate::script_rail::{self, RailType};
use crate::script_road::{self, RoadType};
use crate::script_vehicle::VehicleType;
use crate::services_assert::not_reached;
use crate::vehicle::EngineRef;
use crate::vehicle_type::VehicleType as GameVehicleType;

/// The engine queries' table.
fn capabilities(s: &Services) -> &'static Capabilities {
    script_host::engines(s).capabilities
}

/// `ScriptEngine::IsValidEngine`: the engine when it is valid, for the queries that read it.
pub(crate) fn get_valid_engine(s: &Services, engine_id: EngineID) -> Option<EngineRef> {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return None;
    }
    let engines = script_host::engines(s);
    let e = engine_capabilities::get_if_valid(engines.capabilities, engine_id)?;
    if !engine::is_enabled(engines, e) {
        return None;
    }

    /* AIs have only access to engines they can purchase or still have in use.
     * Deity has access to all engined that will be or were available ever. */
    let company = script_host::get_company();
    (script_companymode::is_deity()
        || engine::is_engine_buildable(engines, engine_id, e.r#type(), company)
        || CompanyRef::get(s.command.shared, company)
            .group_all(e.r#type())
            .get_num_engines(engine_id)
            > 0)
    .then_some(e)
}

/// `ScriptEngine::IsValidEngine`: checks whether the given engine type is valid. An engine is
/// valid for a company if it has at least one vehicle of this engine or it's currently
/// buildable.
pub(crate) fn is_valid_engine(s: &Services, engine_id: EngineID) -> bool {
    get_valid_engine(s, engine_id).is_some()
}

/// `ScriptEngine::IsBuildable`: checks whether the given engine type is buildable for a
/// company.
pub(crate) fn is_buildable(s: &Services, engine_id: EngineID) -> bool {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return false;
    }
    let engines = script_host::engines(s);
    engine_capabilities::get_if_valid(engines.capabilities, engine_id).is_some_and(|e| {
        engine::is_engine_buildable(engines, engine_id, e.r#type(), script_host::get_company())
    })
}

/// The cargo with the first maximum capacity over the parts of engine `e`, or `INVALID_CARGO`
/// when no part carries anything.
pub(crate) fn cargo_type_of(s: &Capabilities, e: EngineRef) -> CargoType {
    first_maximum(&get_capacity_of_articulated_parts(s, e.index()))
}

/// `std::max_element` of the capacities, as its cargo: the first maximum, where
/// `Iterator::max_by_key` returns the last. `INVALID_CARGO` when that capacity is zero.
#[expect(
    clippy::cast_possible_truncation,
    reason = "CargoType(std::distance(...)) of an index below NUM_CARGO"
)]
fn first_maximum(cap: &CargoArray) -> CargoType {
    let mut it = 0;
    for (cargo, &amount) in cap.iter().enumerate() {
        if cap[it] < amount {
            it = cargo;
        }
    }
    if cap[it] == 0 {
        return CargoType::INVALID_CARGO;
    }

    CargoType::from_base(it as u8)
}

/// The first non-zero capacity over the parts of a road vehicle or train engine `e`, or `None`
/// when there is none; the default capacity of a ship or aircraft.
pub(crate) fn capacity_of(s: &Capabilities, e: EngineRef) -> Option<u32> {
    match e.r#type() {
        GameVehicleType::VEH_ROAD | GameVehicleType::VEH_TRAIN => {
            get_capacity_of_articulated_parts(s, e.index())
                .into_iter()
                .find(|&cap| cap != 0)
        }

        GameVehicleType::VEH_SHIP | GameVehicleType::VEH_AIRCRAFT => Some(
            engine_capabilities::get_display_default_capacity(s, e, None),
        ),

        _ => not_reached(),
    }
}

/// The displayed maximum speed of engine `e`, an aircraft's divided by the plane speed setting.
pub(crate) fn max_speed_of(s: &Capabilities, e: EngineRef) -> u32 {
    let mut max_speed = engine_capabilities::get_display_max_speed(s, e); // km-ish/h
    if e.r#type() == GameVehicleType::VEH_AIRCRAFT {
        max_speed /= u32::from(s.shared.settings().plane_speed());
    }
    max_speed
}

/// The script's type of engine `e`.
pub(crate) fn vehicle_type_of(e: EngineRef) -> VehicleType {
    match e.r#type() {
        GameVehicleType::VEH_ROAD => VehicleType::VT_ROAD,
        GameVehicleType::VEH_TRAIN => VehicleType::VT_RAIL,
        GameVehicleType::VEH_SHIP => VehicleType::VT_WATER,
        GameVehicleType::VEH_AIRCRAFT => VehicleType::VT_AIR,
        _ => not_reached(),
    }
}

/// `IsWagon` of a valid engine.
fn is_wagon_engine(e: EngineRef) -> bool {
    vehicle_type_of(e) == VehicleType::VT_RAIL && e.rail_veh_info().power() == 0
}

/// `ScriptEngine::GetCargoType`: get the cargo-type of an engine. In case it can transport
/// multiple cargoes, it returns the first/main.
pub(crate) fn get_cargo_type(s: &Services, engine_id: EngineID) -> CargoType {
    get_valid_engine(s, engine_id).map_or(CargoType::INVALID_CARGO, |e| {
        cargo_type_of(capabilities(s), e)
    })
}

/// `ScriptEngine::CanRefitCargo`: check if the cargo of an engine can be refitted to your
/// requested. If the engine already allows this cargo, the function also returns true. In case
/// of articulated vehicles the function decides whether at least one part can carry the cargo.
pub(crate) fn can_refit_cargo(s: &Services, engine_id: EngineID, cargo_type: CargoType) -> bool {
    if !is_valid_engine(s, engine_id) {
        return false;
    }
    if !is_valid_cargo(cargo_type) {
        return false;
    }

    get_union_of_articulated_refit_masks(capabilities(s), engine_id, true).has_bit(cargo_type)
}

/// `ScriptEngine::CanPullCargo`: check if the engine can pull a wagon with the given cargo.
pub(crate) fn can_pull_cargo(s: &Services, engine_id: EngineID, cargo_type: CargoType) -> bool {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return false;
    };
    if vehicle_type_of(e) != VehicleType::VT_RAIL {
        return false;
    }
    if !is_valid_cargo(cargo_type) {
        return false;
    }

    e.rail_veh_info().ai_passenger_only() != 1
        || has_cargo_class(
            cargo_type,
            CargoClasses::from_element(CargoClass::Passengers),
        )
}

/// `ScriptEngine::GetCapacity`: get the capacity of an engine. In case it can transport
/// multiple cargoes, it returns the first/main.
pub(crate) fn get_capacity(s: &Services, engine_id: EngineID) -> i64 {
    get_valid_engine(s, engine_id)
        .and_then(|e| capacity_of(capabilities(s), e))
        .map_or(-1, i64::from)
}

/// `ScriptEngine::GetReliability`: get the reliability of an engine.
pub(crate) fn get_reliability(s: &Services, engine_id: EngineID) -> i64 {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return -1;
    };
    if is_wagon_engine(e) {
        return -1;
    }

    i64::from(crate::math::to_percent16(u32::from(e.reliability())))
}

/// `ScriptEngine::GetMaxSpeed`: get the maximum speed of an engine.
pub(crate) fn get_max_speed(s: &Services, engine_id: EngineID) -> i64 {
    get_valid_engine(s, engine_id).map_or(-1, |e| i64::from(max_speed_of(capabilities(s), e)))
}

/// `ScriptEngine::GetPrice`: get the new cost of an engine.
pub(crate) fn get_price(s: &Services, engine_id: EngineID) -> i64 {
    get_valid_engine(s, engine_id).map_or(-1, |e| engine_capabilities::get_cost(capabilities(s), e))
}

/// `ScriptEngine::GetMaxAge`: get the maximum age of a brand new engine.
pub(crate) fn get_max_age(s: &Services, engine_id: EngineID) -> i64 {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return -1;
    };
    if is_wagon_engine(e) {
        return -1;
    }

    i64::from(engine_capabilities::get_life_length_in_days(capabilities(s), e).base())
}

/// `ScriptEngine::GetRunningCost`: get the running cost of an engine.
pub(crate) fn get_running_cost(s: &Services, engine_id: EngineID) -> i64 {
    get_valid_engine(s, engine_id).map_or(-1, |e| {
        engine_capabilities::get_running_cost(capabilities(s), e)
    })
}

/// `ScriptEngine::GetPower`: get the power of an engine.
pub(crate) fn get_power(s: &Services, engine_id: EngineID) -> i64 {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return -1;
    };
    if !matches!(
        vehicle_type_of(e),
        VehicleType::VT_RAIL | VehicleType::VT_ROAD
    ) {
        return -1;
    }
    if is_wagon_engine(e) {
        return -1;
    }

    i64::from(engine_capabilities::get_power(capabilities(s), e))
}

/// `ScriptEngine::GetWeight`: get the weight of an engine.
pub(crate) fn get_weight(s: &Services, engine_id: EngineID) -> i64 {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return -1;
    };
    if !matches!(
        vehicle_type_of(e),
        VehicleType::VT_RAIL | VehicleType::VT_ROAD
    ) {
        return -1;
    }

    i64::from(engine_capabilities::get_display_weight(capabilities(s), e))
}

/// `ScriptEngine::GetMaxTractiveEffort`: get the maximum tractive effort of an engine.
pub(crate) fn get_max_tractive_effort(s: &Services, engine_id: EngineID) -> i64 {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return -1;
    };
    if !matches!(
        vehicle_type_of(e),
        VehicleType::VT_RAIL | VehicleType::VT_ROAD
    ) {
        return -1;
    }
    if is_wagon_engine(e) {
        return -1;
    }

    i64::from(engine_capabilities::get_display_max_tractive_effort(capabilities(s), e) / 1000)
}

/// `ScriptEngine::GetDesignDate`: get the calendar-date this engine was designed.
pub(crate) fn get_design_date(s: &Services, engine_id: EngineID) -> Date {
    get_valid_engine(s, engine_id).map_or(Date::DATE_INVALID, |e| {
        Date::from_underlying(e.intro_date().base())
    })
}

/// `ScriptEngine::GetVehicleType`: get the type of an engine.
pub(crate) fn get_vehicle_type(s: &Services, engine_id: EngineID) -> VehicleType {
    get_valid_engine(s, engine_id).map_or(VehicleType::VT_INVALID, vehicle_type_of)
}

/// `ScriptEngine::IsWagon`: check if an engine is a wagon.
pub(crate) fn is_wagon(s: &Services, engine_id: EngineID) -> bool {
    get_valid_engine(s, engine_id).is_some_and(is_wagon_engine)
}

/// `ScriptEngine::CanRunOnRail`: check if a train vehicle can run on a `RailType`.
pub(crate) fn can_run_on_rail(
    s: &Services,
    engine_id: EngineID,
    track_rail_type: RailType,
) -> bool {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return false;
    };
    if vehicle_type_of(e) != VehicleType::VT_RAIL {
        return false;
    }
    if !script_rail::is_rail_type_available(s.command.shared, track_rail_type) {
        return false;
    }

    crate::rail::is_compatible_rail_types(
        s.command.shared,
        e.rail_veh_info().railtypes(),
        script_rail::game_rail_type(track_rail_type),
    )
}

/// `ScriptEngine::HasPowerOnRail`: check if a train engine has power on a `RailType`.
pub(crate) fn has_power_on_rail(
    s: &Services,
    engine_id: EngineID,
    track_rail_type: RailType,
) -> bool {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return false;
    };
    if vehicle_type_of(e) != VehicleType::VT_RAIL {
        return false;
    }
    if !script_rail::is_rail_type_available(s.command.shared, track_rail_type) {
        return false;
    }

    crate::rail::has_power_on_rail_types(
        s.command.shared,
        e.rail_veh_info().railtypes(),
        script_rail::game_rail_type(track_rail_type),
    )
}

/// `ScriptEngine::HasPowerOnRoad`: check if a road vehicle has power on a `RoadType`.
/// `CanRunOnRoad`'s native body forwards here.
pub(crate) fn has_power_on_road(s: &Services, engine_id: EngineID, road_type: RoadType) -> bool {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return false;
    };
    if vehicle_type_of(e) != VehicleType::VT_ROAD {
        return false;
    }
    if !script_road::is_road_type_available(s.command.shared, road_type) {
        return false;
    }

    crate::road::has_power_on_road(
        s.command.shared,
        e.road_veh_info().roadtype(),
        script_road::game_road_type(road_type),
    )
}

/// `ScriptEngine::GetRoadType`: get the `RoadType` of the engine.
pub(crate) fn get_road_type(s: &Services, engine_id: EngineID) -> RoadType {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return RoadType::ROADTYPE_INVALID;
    };
    if vehicle_type_of(e) != VehicleType::VT_ROAD {
        return RoadType::ROADTYPE_INVALID;
    }

    script_road::script_road_type(e.road_veh_info().roadtype())
}

/// `ScriptEngine::GetRailType`: get the first `RailType` of the engine.
pub(crate) fn get_rail_type(s: &Services, engine_id: EngineID) -> RailType {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return RailType::RAILTYPE_INVALID;
    };
    if vehicle_type_of(e) != VehicleType::VT_RAIL {
        return RailType::RAILTYPE_INVALID;
    }

    get_nth_set_bit(e.rail_veh_info().railtypes().base(), 0)
        .map_or(RailType::RAILTYPE_INVALID, |railtype| {
            script_rail::script_rail_type(GameRailType::from_underlying(railtype))
        })
}

/// `ScriptEngine::GetAllRailTypes` after its preconditions and the native list's construction:
/// add each `RailType` of the train engine `engine_id` to `list`.
pub(crate) fn get_all_rail_types(s: &Services, engine_id: EngineID, list: &mut List) {
    let e = engine_capabilities::get(capabilities(s), engine_id);
    for railtype in e.rail_veh_info().railtypes().iter() {
        list.add_item(i64::from(railtype.to_underlying()), 0);
    }
}

/// `ScriptEngine::IsArticulated`: check if the engine is articulated.
pub(crate) fn is_articulated(s: &Services, engine_id: EngineID) -> bool {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return false;
    };
    if !matches!(
        vehicle_type_of(e),
        VehicleType::VT_ROAD | VehicleType::VT_RAIL
    ) {
        return false;
    }

    engine_capabilities::is_articulated_engine(capabilities(s), engine_id)
}

/// `ScriptEngine::GetPlaneType`: get the `PlaneType` of the engine.
pub(crate) fn get_plane_type(s: &Services, engine_id: EngineID) -> PlaneType {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return PlaneType::PT_INVALID;
    };
    if vehicle_type_of(e) != VehicleType::VT_AIR {
        return PlaneType::PT_INVALID;
    }

    PlaneType::from_underlying(i32::from(e.aircraft_veh_info().subtype()))
}

/// `ScriptEngine::GetMaximumOrderDistance`: get the maximum allowed distance between two orders
/// for an engine.
pub(crate) fn get_maximum_order_distance(s: &Services, engine_id: EngineID) -> i64 {
    let Some(e) = get_valid_engine(s, engine_id) else {
        return 0;
    };
    if vehicle_type_of(e) != VehicleType::VT_AIR {
        return 0;
    }

    let range = || i64::from(engine_capabilities::get_range(capabilities(s), e));
    range() * range()
}

/// `ScriptEngine::EnableForCompany` for `allow`, and `ScriptEngine::DisableForCompany` for not:
/// allows a company to use an engine before its intro date or after retirement, or forbids it
/// before its natural retirement. The company is resolved before the deity check, as in the
/// original, so `ResolveCompanyID`'s assertion comes first.
fn control_for_company(
    s: &Services,
    engine_id: EngineID,
    company: CompanyID,
    allow: bool,
    plan: &mut CommandPlan,
) -> bool {
    let company = resolve_company_id(s.command.shared, company);

    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_engine(s, engine_id)) {
        return false;
    }
    if !enforce_precondition(company != CompanyID::COMPANY_INVALID) {
        return false;
    }

    plan.write(&CmdEngineCtrl {
        engine_id,
        company_id: from_script_company_id(company),
        allow,
    });
    true
}

/// `ScriptEngine::IsValidEngine`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_is_valid(s: &Services, engine_id: u16) -> u8 {
    u8::from(is_valid_engine(s, EngineID::from_base(engine_id)))
}

/// `ScriptEngine::IsBuildable`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_is_buildable(s: &Services, engine_id: u16) -> u8 {
    u8::from(is_buildable(s, EngineID::from_base(engine_id)))
}

/// `ScriptEngine::GetCargoType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_cargo_type(s: &Services, engine_id: u16) -> u8 {
    get_cargo_type(s, EngineID::from_base(engine_id)).base()
}

/// `ScriptEngine::CanRefitCargo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_can_refit_cargo(
    s: &Services,
    engine_id: u16,
    cargo_type: u8,
) -> u8 {
    u8::from(can_refit_cargo(
        s,
        EngineID::from_base(engine_id),
        CargoType::from_base(cargo_type),
    ))
}

/// `ScriptEngine::CanPullCargo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_can_pull_cargo(
    s: &Services,
    engine_id: u16,
    cargo_type: u8,
) -> u8 {
    u8::from(can_pull_cargo(
        s,
        EngineID::from_base(engine_id),
        CargoType::from_base(cargo_type),
    ))
}

/// `ScriptEngine::GetCapacity`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_capacity(s: &Services, engine_id: u16) -> i64 {
    get_capacity(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetReliability`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_reliability(s: &Services, engine_id: u16) -> i64 {
    get_reliability(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetMaxSpeed`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_max_speed(s: &Services, engine_id: u16) -> i64 {
    get_max_speed(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetPrice`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_price(s: &Services, engine_id: u16) -> i64 {
    get_price(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetMaxAge`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_max_age(s: &Services, engine_id: u16) -> i64 {
    get_max_age(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetRunningCost`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_running_cost(s: &Services, engine_id: u16) -> i64 {
    get_running_cost(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetPower`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_power(s: &Services, engine_id: u16) -> i64 {
    get_power(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetWeight`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_weight(s: &Services, engine_id: u16) -> i64 {
    get_weight(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetMaxTractiveEffort`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_max_tractive_effort(
    s: &Services,
    engine_id: u16,
) -> i64 {
    get_max_tractive_effort(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetDesignDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_design_date(s: &Services, engine_id: u16) -> Date {
    get_design_date(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetVehicleType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_vehicle_type(
    s: &Services,
    engine_id: u16,
) -> VehicleType {
    get_vehicle_type(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::IsWagon`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_is_wagon(s: &Services, engine_id: u16) -> u8 {
    u8::from(is_wagon(s, EngineID::from_base(engine_id)))
}

/// `ScriptEngine::CanRunOnRail`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_can_run_on_rail(
    s: &Services,
    engine_id: u16,
    track_rail_type: RailType,
) -> u8 {
    u8::from(can_run_on_rail(
        s,
        EngineID::from_base(engine_id),
        track_rail_type,
    ))
}

/// `ScriptEngine::HasPowerOnRail`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_has_power_on_rail(
    s: &Services,
    engine_id: u16,
    track_rail_type: RailType,
) -> u8 {
    u8::from(has_power_on_rail(
        s,
        EngineID::from_base(engine_id),
        track_rail_type,
    ))
}

/// `ScriptEngine::HasPowerOnRoad`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_has_power_on_road(
    s: &Services,
    engine_id: u16,
    road_type: RoadType,
) -> u8 {
    u8::from(has_power_on_road(
        s,
        EngineID::from_base(engine_id),
        road_type,
    ))
}

/// `ScriptEngine::GetRoadType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_road_type(s: &Services, engine_id: u16) -> RoadType {
    get_road_type(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetRailType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_rail_type(s: &Services, engine_id: u16) -> RailType {
    get_rail_type(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::IsArticulated`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_is_articulated(s: &Services, engine_id: u16) -> u8 {
    u8::from(is_articulated(s, EngineID::from_base(engine_id)))
}

/// `ScriptEngine::GetPlaneType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_plane_type(s: &Services, engine_id: u16) -> PlaneType {
    get_plane_type(s, EngineID::from_base(engine_id))
}

/// `ScriptEngine::GetMaximumOrderDistance`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_maximum_order_distance(
    s: &Services,
    engine_id: u16,
) -> i64 {
    get_maximum_order_distance(s, EngineID::from_base(engine_id))
}

/// [`get_all_rail_types`] for the native `ScriptEngine::GetAllRailTypes`.
///
/// # Safety
/// `list` is the live list of the object the caller constructed.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_engine_all_rail_types(
    s: &Services,
    engine_id: u16,
    list: *mut List,
) {
    // SAFETY: The caller's contract.
    get_all_rail_types(s, EngineID::from_base(engine_id), unsafe { &mut *list });
}

/// `ScriptEngine::EnableForCompany`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_enable_for_company(
    plan: &mut CommandPlan,
    s: &Services,
    engine_id: u16,
    company: CompanyID,
) -> u8 {
    u8::from(control_for_company(
        s,
        EngineID::from_base(engine_id),
        company,
        true,
        plan,
    ))
}

/// `ScriptEngine::DisableForCompany`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_engine_disable_for_company(
    plan: &mut CommandPlan,
    s: &Services,
    engine_id: u16,
    company: CompanyID,
) -> u8 {
    u8::from(control_for_company(
        s,
        EngineID::from_base(engine_id),
        company,
        false,
        plan,
    ))
}

#[cfg(test)]
mod tests;
