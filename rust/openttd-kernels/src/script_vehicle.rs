/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build vehicles (`script_vehicle.cpp`): validity, the vehicle queries
//! and the preconditions of the command wrappers.
//!
//! Each entry resolves its vehicle once, through [`get_valid_vehicle`] or
//! [`get_primary_vehicle`]: the original's repeated `IsValidVehicle`, `IsPrimaryVehicle` and
//! `GetNumWagons` calls have no write between them. A free wagon is valid but not primary, so
//! each query keeps the check its original has. A record a lookup returns is live, and the
//! caller holds the game-state mutex.
//!
//! A wagon index stays the script's `SQInteger` up to the walk. The original tests it only
//! against `GetNumWagons`, so a negative index means the first unit.

use crate::cargo_type::CargoType;
use crate::command::with_cost;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::engine_type::EngineID;
use crate::group_type::GroupID;
use crate::math::{clamp, to_percent16};
use crate::network_type::ClientID;
use crate::order_type::OrderType;
use crate::road::CmdTurnRoadVeh;
use crate::script_cargo::is_valid_cargo;
use crate::script_company::{CompanyID, to_script_company_id};
use crate::script_companymode;
use crate::script_engine::is_buildable;
use crate::script_error::{
    ERR_CAT_BIT_SIZE, ERR_CAT_VEHICLE, enforce_company_mode_valid,
    enforce_deity_or_company_mode_valid, enforce_precondition, enforce_precondition_custom_error,
    enforce_precondition_encoded_text,
};
use crate::script_gamesettings::is_disabled_vehicle_type;
use crate::script_host::{self, Services};
use crate::script_map::{get_map_size_x, get_map_size_y};
use crate::script_object::{CommandPlan, FatalError};
use crate::script_road::{self, RoadType};
use crate::script_text::{self, TextInput};
use crate::script_types::ScriptErrorType;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::signs_cmd::utf8_string_length;
use crate::tile_type::{TILE_SIZE, TileIndex};
use crate::train::CmdReverseTrainDirection;
use crate::vehicle::VehicleRef;
use crate::vehicle_base::{self, VehState};
use crate::vehicle_transactions::build::{self, CmdBuildVehicle};
use crate::vehicle_transactions::clone::CmdCloneVehicle;
use crate::vehicle_transactions::mass::CmdSendVehicleToDepot;
use crate::vehicle_transactions::rail::CmdMoveRailVehicle;
use crate::vehicle_transactions::refit::{self, CmdRefitVehicle};
use crate::vehicle_transactions::{CmdRenameVehicle, CmdSellVehicle, CmdStartStopVehicle};
use crate::vehicle_type::{
    DepotCommandFlag, DepotCommandFlags, MAX_LENGTH_VEHICLE_NAME_CHARS, VehicleID,
    VehicleType as GameVehicleType,
};
use crate::vehiclelist::VehicleListIdentifier;

/// `ScriptVehicle::ErrorMessages`: all vehicle related error messages.
impl ScriptErrorType {
    /// Base for vehicle related errors: `ScriptError::ERR_CAT_VEHICLE <<
    /// ScriptError::ERR_CAT_BIT_SIZE`.
    pub const ERR_VEHICLE_BASE: Self = Self::from_base(ERR_CAT_VEHICLE << ERR_CAT_BIT_SIZE);
    /// Vehicle can't be built due to game settings.
    pub const ERR_VEHICLE_BUILD_DISABLED: Self = Self::from_base(Self::ERR_VEHICLE_BASE.base() + 3);
}

/// `ScriptVehicle::VehicleType`: the type of a vehicle available in the game. Trams for
/// example are road vehicles, as maglev is a rail vehicle.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleType(u32);
crate::enum_type::impl_underlying!(VehicleType, u32; to_underlying, from_underlying);
impl VehicleType {
    /// Rail type vehicle.
    pub const VT_RAIL: Self = Self(0);
    /// Road type vehicle (bus / truck).
    pub const VT_ROAD: Self = Self(1);
    /// Water type vehicle.
    pub const VT_WATER: Self = Self(2);
    /// Air type vehicle.
    pub const VT_AIR: Self = Self(3);
    /// Invalid vehicle type.
    pub const VT_INVALID: Self = Self(0xFF);
}

/// `(::VehicleType)vehicle_type`: the script `VehicleType` as the game's.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the script API's (::VehicleType) casts of the script VehicleType"
)]
pub(crate) fn game_vehicle_type(vehicle_type: VehicleType) -> GameVehicleType {
    GameVehicleType::from_underlying(vehicle_type.0 as u8)
}

/// `ScriptVehicle::VehicleState`: the different states a vehicle can be in.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleState(u32);
impl VehicleState {
    /// The vehicle is currently running.
    pub const VS_RUNNING: Self = Self(0);
    /// The vehicle is stopped manually.
    pub const VS_STOPPED: Self = Self(1);
    /// The vehicle is stopped in the depot.
    pub const VS_IN_DEPOT: Self = Self(2);
    /// The vehicle is stopped at a station and is currently loading or unloading.
    pub const VS_AT_STATION: Self = Self(3);
    /// The vehicle has broken down and will start running again in a while.
    pub const VS_BROKEN: Self = Self(4);
    /// The vehicle is crashed (and will never run again).
    pub const VS_CRASHED: Self = Self(5);
    /// An invalid vehicle state.
    pub const VS_INVALID: Self = Self(0xFF);
}

/// `v->IsPrimaryVehicle() || (v->type == VEH_TRAIN && Train::From(v)->IsFreeWagon())`: whether
/// `v` heads a chain a script may name.
pub(crate) fn is_primary_vehicle_or_free_wagon(v: VehicleRef) -> bool {
    v.is_primary_vehicle()
        || (v.r#type() == GameVehicleType::VEH_TRAIN
            && crate::ground_vehicle::is_free_wagon(v.subtype()))
}

/// `ScriptVehicle::IsValidVehicle`: the vehicle when it is valid, for the queries that read it.
pub(crate) fn get_valid_vehicle(s: &Services, vehicle_id: VehicleID) -> Option<VehicleRef> {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return None;
    }
    let v = crate::orders::vehicle_get_if_valid(vehicle_id, script_host::vehicles(s).orders())?;
    ((v.owner() == script_host::get_company() || script_companymode::is_deity())
        && is_primary_vehicle_or_free_wagon(v))
    .then_some(v)
}

/// `ScriptVehicle::IsPrimaryVehicle`: the vehicle when it is valid and primary.
pub(crate) fn get_primary_vehicle(s: &Services, vehicle_id: VehicleID) -> Option<VehicleRef> {
    get_valid_vehicle(s, vehicle_id).filter(|v| v.is_primary_vehicle())
}

/// `ScriptVehicle::IsValidVehicle`: checks whether the given vehicle is valid and owned by
/// you.
pub(crate) fn is_valid_vehicle(s: &Services, vehicle_id: VehicleID) -> bool {
    get_valid_vehicle(s, vehicle_id).is_some()
}

/// `ScriptVehicle::IsPrimaryVehicle`: checks whether this is a primary vehicle.
pub(crate) fn is_primary_vehicle(s: &Services, vehicle_id: VehicleID) -> bool {
    get_primary_vehicle(s, vehicle_id).is_some()
}

/// `ScriptVehicle::GetOwner`: get the owner of a vehicle.
pub(crate) fn get_owner(s: &Services, vehicle_id: VehicleID) -> CompanyID {
    get_valid_vehicle(s, vehicle_id).map_or(CompanyID::COMPANY_INVALID, |v| {
        to_script_company_id(v.owner())
    })
}

/// `ScriptVehicle::GetNumWagons` of a valid vehicle.
fn num_wagons(v: VehicleRef) -> i64 {
    let mut num = 1;

    if v.r#type() == GameVehicleType::VEH_TRAIN {
        let mut v = v;
        while let Some(next) = v.next_unit() {
            v = next;
            num += 1;
        }
    }

    num
}

/// `while (wagon-- > 0) v = v->GetNextUnit();` from the train `v`, whose units the caller has
/// counted past `wagon`.
fn nth_unit(mut v: VehicleRef, mut wagon: i64) -> VehicleRef {
    while wagon > 0 {
        // The original dereferences the unit unchecked: `wagon` is below `GetNumWagons`.
        v = v.next_unit().expect("wagon is below GetNumWagons");
        wagon -= 1;
    }
    v
}

/// `ScriptVehicle::GetNumWagons`: get the number of wagons a vehicle has.
pub(crate) fn get_num_wagons(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_valid_vehicle(s, vehicle_id).map_or(-1, num_wagons)
}

/// `ScriptVehicle::GetLength`: get the length of a the total vehicle in 1/16's of a tile.
pub(crate) fn get_length(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_valid_vehicle(s, vehicle_id)
        .filter(|v| v.is_ground_vehicle())
        .map_or(-1, |v| {
            i64::from(v.get_ground_vehicle_cache().cached_total_length())
        })
}

/// `ScriptVehicle::_BuildVehicleInternal`: internal function used by `BuildVehicle` and
/// `BuildVehicleWithRefit`.
fn build_vehicle_internal(
    s: &Services,
    depot: TileIndex,
    engine_id: EngineID,
    cargo: CargoType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_buildable(s, engine_id)) {
        return false;
    }
    if !enforce_precondition(
        !crate::cargo_type::is_valid_cargo_type(cargo) || is_valid_cargo(cargo),
    ) {
        return false;
    }

    let r#type =
        crate::engine_capabilities::get(script_host::engines(s).capabilities, engine_id).r#type();

    if !enforce_precondition_custom_error(
        !is_disabled_vehicle_type(
            s.command.shared,
            VehicleType::from_underlying(u32::from(r#type.to_underlying())),
        ),
        ScriptErrorType::ERR_VEHICLE_BUILD_DISABLED,
    ) {
        return false;
    }

    plan.write_with_callback(&CmdBuildVehicle {
        tile: depot,
        eid: engine_id,
        use_free_vehicles: true,
        cargo,
        client_id: ClientID::INVALID_CLIENT_ID,
    });
    true
}

/// `ScriptVehicle::BuildVehicle`: builds a vehicle with the given engine at the given depot.
pub(crate) fn build_vehicle(
    s: &Services,
    depot: TileIndex,
    engine_id: EngineID,
    plan: &mut CommandPlan,
) -> bool {
    build_vehicle_internal(s, depot, engine_id, CargoType::INVALID_CARGO, plan)
}

/// `ScriptVehicle::BuildVehicleWithRefit`: builds a vehicle with the given engine at the given
/// depot and refits it to the given cargo.
pub(crate) fn build_vehicle_with_refit(
    s: &Services,
    depot: TileIndex,
    engine_id: EngineID,
    cargo: CargoType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_precondition(is_valid_cargo(cargo)) {
        return false;
    }
    build_vehicle_internal(s, depot, engine_id, cargo, plan)
}

/// `res.Succeeded() ? refit_capacity : -1` of a capacity query. `refit_capacity` is `uint`, so
/// the -1 converts to it: a refused command gives 4294967295.
fn queried_capacity(succeeded: bool, refit_capacity: u32) -> i64 {
    i64::from(if succeeded { refit_capacity } else { u32::MAX })
}

/// `ScriptVehicle::GetBuildWithRefitCapacity`: gets the capacity of a vehicle built at the given
/// depot with the given engine and refitted to the given cargo.
#[expect(
    unsafe_code,
    reason = "the build command's body over call-local native results"
)]
pub(crate) fn get_build_with_refit_capacity(
    s: &Services,
    depot: TileIndex,
    engine_id: EngineID,
    cargo: CargoType,
) -> i64 {
    if !is_buildable(s, engine_id) {
        return -1;
    }
    if !is_valid_cargo(cargo) {
        return -1;
    }

    let common = script_host::vehicles(s).visits().refit.common;
    let (services, base) = (common.transactions.build(), common.base);
    // SAFETY: The tables live for the process, and the three native results live on this stack
    // for the synchronous command, which retains none of them.
    unsafe {
        with_cost(base.cost, |res| {
            with_cost(base.cost, |temporary| {
                with_cost(base.cost, |refit_temporary| {
                    let built = crate::command::command_do(
                        base.commands,
                        res,
                        depot,
                        DoCommandFlags::from_element(DoCommandFlag::QueryCost),
                        |flags| {
                            build::cmd_build_vehicle(
                                services,
                                res.0,
                                temporary.0,
                                refit_temporary.0,
                                flags,
                                CmdBuildVehicle {
                                    tile: depot,
                                    eid: engine_id,
                                    use_free_vehicles: true,
                                    cargo,
                                    client_id: ClientID::INVALID_CLIENT_ID,
                                },
                            )
                        },
                    );
                    queried_capacity(res.succeeded(), built.capacity.total)
                })
            })
        })
    }
}

/// `ScriptVehicle::CloneVehicle`: clones a vehicle at the given depot, copying or cloning its
/// orders.
pub(crate) fn clone_vehicle(
    s: &Services,
    depot: TileIndex,
    vehicle_id: VehicleID,
    share_orders: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_primary_vehicle(s, vehicle_id)) {
        return false;
    }

    plan.write_with_callback(&CmdCloneVehicle {
        tile: depot,
        veh_id: vehicle_id,
        share_orders,
    });
    true
}

/// `IsValidVehicle(vehicle_id) && wagon < GetNumWagons(vehicle_id)`: the vehicle when both hold.
fn get_vehicle_with_wagon(s: &Services, vehicle_id: VehicleID, wagon: i64) -> Option<VehicleRef> {
    get_valid_vehicle(s, vehicle_id).filter(|&v| wagon < num_wagons(v))
}

/// `static_cast<VehicleID>(dest_vehicle_id)`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptVehicle::_MoveWagonInternal's static_cast<VehicleID> of an SQInteger"
)]
fn to_vehicle_id(dest_vehicle_id: i64) -> VehicleID {
    VehicleID::from_base(dest_vehicle_id as u32)
}

/// `ScriptVehicle::_MoveWagonInternal`: internal function used by `MoveWagon` and
/// `MoveWagonChain`.
fn move_wagon_internal(
    s: &Services,
    source: (VehicleID, i64),
    move_attached_wagons: bool,
    dest: (i64, i64),
    plan: &mut CommandPlan,
) -> bool {
    let (source_vehicle_id, source_wagon) = source;
    let (dest_vehicle_id, dest_wagon) = dest;
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    let source = get_vehicle_with_wagon(s, source_vehicle_id, source_wagon);
    enforce_precondition(source.is_some());
    let Some(v) = source else {
        return false;
    };
    let dest = (dest_vehicle_id != -1)
        .then(|| get_vehicle_with_wagon(s, to_vehicle_id(dest_vehicle_id), dest_wagon));
    if !enforce_precondition(dest.is_none_or(|w| w.is_some())) {
        return false;
    }
    let w = dest.flatten();
    if !enforce_precondition(v.r#type() == GameVehicleType::VEH_TRAIN) {
        return false;
    }
    if !enforce_precondition(w.is_none_or(|w| w.r#type() == GameVehicleType::VEH_TRAIN)) {
        return false;
    }

    let v = nth_unit(v, source_wagon);
    let w = w.map(|w| {
        // `Train::Get(dest_vehicle_id)` asserts the whole `SQInteger`, not the `VehicleID`.
        native_assert!(
            u64::from(to_vehicle_id(dest_vehicle_id).base()) == dest_vehicle_id.cast_unsigned()
        );
        nth_unit(w, dest_wagon)
    });

    plan.write(&CmdMoveRailVehicle {
        src_veh: v.index(),
        dest_veh: w.map_or(VehicleID::Invalid, VehicleRef::index),
        move_chain: move_attached_wagons,
    });
    true
}

/// `ScriptVehicle::GetRefitCapacity`: gets the capacity of the given vehicle when refitted to
/// the given cargo type.
#[expect(
    unsafe_code,
    reason = "the refit command's body over call-local native results"
)]
pub(crate) fn get_refit_capacity(s: &Services, vehicle_id: VehicleID, cargo: CargoType) -> i64 {
    if !is_valid_vehicle(s, vehicle_id) {
        return -1;
    }
    if !is_valid_cargo(cargo) {
        return -1;
    }

    let services = script_host::vehicles(s).visits().refit;
    let base = services.common.base;
    // SAFETY: The tables live for the process, and both native results live on this stack for
    // the synchronous command, which retains neither.
    unsafe {
        with_cost(base.cost, |res| {
            with_cost(base.cost, |temporary| {
                let capacity = crate::command::command_do(
                    base.commands,
                    res,
                    // The command has no tile argument.
                    TileIndex::from_base(0),
                    DoCommandFlags::from_element(DoCommandFlag::QueryCost),
                    |flags| {
                        refit::cmd_refit_vehicle(
                            services,
                            res.0,
                            temporary.0,
                            flags,
                            refit_arguments(vehicle_id, cargo),
                        )
                    },
                );
                queried_capacity(res.succeeded(), capacity.total)
            })
        })
    }
}

/// The arguments `GetRefitCapacity` and `RefitVehicle` give `CMD_REFIT_VEHICLE`.
fn refit_arguments(vehicle_id: VehicleID, cargo: CargoType) -> CmdRefitVehicle {
    CmdRefitVehicle {
        veh_id: vehicle_id,
        new_cargo_type: cargo,
        new_subtype: 0,
        auto_refit: false,
        only_this: false,
        num_vehicles: 0,
    }
}

/// `ScriptVehicle::RefitVehicle`: refits a vehicle to the given cargo type.
pub(crate) fn refit_vehicle(
    s: &Services,
    vehicle_id: VehicleID,
    cargo: CargoType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_vehicle(s, vehicle_id) && is_valid_cargo(cargo)) {
        return false;
    }

    plan.write(&refit_arguments(vehicle_id, cargo));
    true
}

/// `ScriptVehicle::SellVehicle`: sells the given vehicle.
pub(crate) fn sell_vehicle(s: &Services, vehicle_id: VehicleID, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    let v = get_valid_vehicle(s, vehicle_id);
    enforce_precondition(v.is_some());
    let Some(v) = v else {
        return false;
    };

    plan.write(&CmdSellVehicle {
        v_id: vehicle_id,
        sell_chain: v.r#type() == GameVehicleType::VEH_TRAIN,
        backup_order: false,
        client_id: ClientID::INVALID_CLIENT_ID,
    });
    true
}

/// `ScriptVehicle::_SellWagonInternal`: internal function used by `SellWagon` and
/// `SellWagonChain`.
fn sell_wagon_internal(
    s: &Services,
    vehicle_id: VehicleID,
    wagon: i64,
    sell_attached_wagons: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    let v = get_vehicle_with_wagon(s, vehicle_id, wagon);
    enforce_precondition(v.is_some());
    let Some(v) = v else {
        return false;
    };
    if !enforce_precondition(v.r#type() == GameVehicleType::VEH_TRAIN) {
        return false;
    }

    plan.write(&CmdSellVehicle {
        v_id: nth_unit(v, wagon).index(),
        sell_chain: sell_attached_wagons,
        backup_order: false,
        client_id: ClientID::INVALID_CLIENT_ID,
    });
    true
}

/// `ScriptVehicle::SendVehicleToDepot` with no `depot_cmd`, and
/// `ScriptVehicle::SendVehicleToDepotForServicing` with `DepotCommandFlag::Service`: sends the
/// given vehicle to a depot.
fn send_vehicle_to_depot(
    s: &Services,
    vehicle_id: VehicleID,
    depot_cmd: DepotCommandFlags,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_primary_vehicle(s, vehicle_id)) {
        return false;
    }

    plan.write(&CmdSendVehicleToDepot {
        veh_id: vehicle_id,
        depot_cmd,
        vli: VehicleListIdentifier::default(),
    });
    true
}

/// `ScriptVehicle::IsInDepot`: check if a vehicle is in a depot.
pub(crate) fn is_in_depot(s: &Services, vehicle_id: VehicleID) -> bool {
    get_valid_vehicle(s, vehicle_id)
        .is_some_and(|v| vehicle_base::is_chain_in_depot(v, ground_vehicles(s)))
}

/// `ScriptVehicle::IsStoppedInDepot`: check if a vehicle is in a depot and stopped.
pub(crate) fn is_stopped_in_depot(s: &Services, vehicle_id: VehicleID) -> bool {
    get_valid_vehicle(s, vehicle_id)
        .is_some_and(|v| vehicle_base::is_stopped_in_depot(v, ground_vehicles(s)))
}

/// The ground vehicle table.
fn ground_vehicles(s: &Services) -> &'static crate::ground_vehicle::Services {
    script_host::vehicles(s)
        .orders()
        .scheduler()
        .train()
        .physics
}

/// `ScriptVehicle::StartStopVehicle`: starts or stops the given vehicle depending on the
/// current state.
pub(crate) fn start_stop_vehicle(
    s: &Services,
    vehicle_id: VehicleID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_primary_vehicle(s, vehicle_id)) {
        return false;
    }

    plan.write(&CmdStartStopVehicle {
        veh_id: vehicle_id,
        evaluate_startstop_cb: false,
    });
    true
}

/// Which command [`reverse_vehicle`] planned; the native wrapper names it.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReversePlan(u8);
impl ReversePlan {
    /// A precondition failed: the body set the error.
    pub const REFUSED: Self = Self(0);
    /// `CMD_TURN_ROADVEH`.
    pub const TURN_ROADVEH: Self = Self(1);
    /// `CMD_REVERSE_TRAIN_DIRECTION`.
    pub const REVERSE_TRAIN_DIRECTION: Self = Self(2);
}

/// `ScriptVehicle::ReverseVehicle`: turn the given vehicle so it'll drive the other way.
pub(crate) fn reverse_vehicle(
    s: &Services,
    vehicle_id: VehicleID,
    plan: &mut CommandPlan,
) -> ReversePlan {
    if !enforce_company_mode_valid(s.command.shared) {
        return ReversePlan::REFUSED;
    }
    let v = get_primary_vehicle(s, vehicle_id);
    enforce_precondition(v.is_some());
    let Some(v) = v else {
        return ReversePlan::REFUSED;
    };
    if !enforce_precondition(matches!(
        v.r#type(),
        GameVehicleType::VEH_ROAD | GameVehicleType::VEH_TRAIN
    )) {
        return ReversePlan::REFUSED;
    }

    match v.r#type() {
        GameVehicleType::VEH_ROAD => {
            plan.write(&CmdTurnRoadVeh { veh_id: vehicle_id });
            ReversePlan::TURN_ROADVEH
        }
        GameVehicleType::VEH_TRAIN => {
            plan.write(&CmdReverseTrainDirection {
                veh_id: vehicle_id,
                reverse_single_veh: false,
            });
            ReversePlan::REVERSE_TRAIN_DIRECTION
        }
        _ => not_reached(),
    }
}

/// `ScriptVehicle::SetName`: set the name of a vehicle.
pub(crate) fn set_name(
    s: &Services,
    vehicle_id: VehicleID,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_company_mode_valid(s.command.shared) {
        return Ok(false);
    }
    if !enforce_precondition(is_primary_vehicle(s, vehicle_id)) {
        return Ok(false);
    }
    if !enforce_precondition(!name.is_null()) {
        return Ok(false);
    }
    let text = script_text::encode(name)?.get_decoded_string();
    if !enforce_precondition_encoded_text(&text) {
        return Ok(false);
    }
    if !enforce_precondition_custom_error(
        utf8_string_length(s.command.shared, ByteSpan::of(&text)) < MAX_LENGTH_VEHICLE_NAME_CHARS,
        ScriptErrorType::ERR_PRECONDITION_STRING_TOO_LONG,
    ) {
        return Ok(false);
    }

    plan.write(&CmdRenameVehicle {
        veh_id: vehicle_id,
        text: text.as_slice(),
    });
    Ok(true)
}

/// `Clamp(pos / TILE_SIZE, 0, map_size - 2)` of an aircraft's position. `TILE_SIZE` is `uint`,
/// so the division is unsigned: a position beyond the northern edge gives the far edge.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetMapSizeX() - 2 converted to Clamp's int"
)]
fn clamped_tile_coordinate(pos: i32, map_size: i64) -> u32 {
    clamp(
        (pos.cast_unsigned() / TILE_SIZE).cast_signed(),
        0,
        (map_size - 2) as i32,
    )
    .cast_unsigned()
}

/// `ScriptVehicle::GetLocation`: get the current location of a vehicle.
pub(crate) fn get_location(s: &Services, vehicle_id: VehicleID) -> TileIndex {
    let Some(v) = get_valid_vehicle(s, vehicle_id) else {
        return TileIndex::INVALID_TILE;
    };

    if v.r#type() == GameVehicleType::VEH_AIRCRAFT {
        let world = script_host::world(s);
        let x = clamped_tile_coordinate(v.x_pos(), get_map_size_x(&world));
        let y = clamped_tile_coordinate(v.y_pos(), get_map_size_y(&world));
        return world.dimensions.tile_xy(x, y);
    }

    v.tile()
}

/// `ScriptVehicle::GetEngineType`: get the engine-type of a vehicle.
pub(crate) fn get_engine_type(s: &Services, vehicle_id: VehicleID) -> EngineID {
    get_valid_vehicle(s, vehicle_id).map_or(EngineID::Invalid, VehicleRef::engine_type)
}

/// The unit `GetWagonEngineType` and `GetWagonAge` read: the `wagon`th of a train, any other
/// vehicle itself.
fn get_wagon(s: &Services, vehicle_id: VehicleID, wagon: i64) -> Option<VehicleRef> {
    let v = get_vehicle_with_wagon(s, vehicle_id, wagon)?;
    Some(if v.r#type() == GameVehicleType::VEH_TRAIN {
        nth_unit(v, wagon)
    } else {
        v
    })
}

/// `ScriptVehicle::GetWagonEngineType`: get the engine-type of a wagon.
pub(crate) fn get_wagon_engine_type(s: &Services, vehicle_id: VehicleID, wagon: i64) -> EngineID {
    get_wagon(s, vehicle_id, wagon).map_or(EngineID::Invalid, VehicleRef::engine_type)
}

/// `ScriptVehicle::GetUnitNumber`: get the unitnumber of a vehicle.
pub(crate) fn get_unit_number(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, |v| i64::from(v.unitnumber()))
}

/// `ScriptVehicle::GetAge`: get the current age of a vehicle.
pub(crate) fn get_age(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_valid_vehicle(s, vehicle_id).map_or(-1, |v| i64::from(v.age().base()))
}

/// `ScriptVehicle::GetWagonAge`: get the current age of a second (or third, etc.) engine in a
/// train vehicle.
pub(crate) fn get_wagon_age(s: &Services, vehicle_id: VehicleID, wagon: i64) -> i64 {
    get_wagon(s, vehicle_id, wagon).map_or(-1, |v| i64::from(v.age().base()))
}

/// `ScriptVehicle::GetMaxAge`: get the maximum age of a vehicle.
pub(crate) fn get_max_age(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, |v| i64::from(v.max_age().base()))
}

/// `ScriptVehicle::GetAgeLeft`: get the age a vehicle has left (maximum - current).
pub(crate) fn get_age_left(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, |v| {
        i64::from(v.max_age().base().wrapping_sub(v.age().base()))
    })
}

/// `ScriptVehicle::GetCurrentSpeed`: get the current speed of a vehicle.
pub(crate) fn get_current_speed(s: &Services, vehicle_id: VehicleID) -> i64 {
    let Some(v) = get_primary_vehicle(s, vehicle_id) else {
        return -1;
    };
    let vehstatus = v.vehstatus();
    if vehstatus.test(VehState::Stopped) || vehstatus.test(VehState::Crashed) {
        return 0;
    }
    i64::from(vehicle_base::get_display_speed(v)) // km-ish/h
}

/// `ScriptVehicle::GetState`: get the current state of a vehicle.
pub(crate) fn get_state(s: &Services, vehicle_id: VehicleID) -> VehicleState {
    let Some(v) = get_valid_vehicle(s, vehicle_id) else {
        return VehicleState::VS_INVALID;
    };
    let vehstatus = v.vehstatus();

    if vehstatus.test(VehState::Crashed) {
        return VehicleState::VS_CRASHED;
    }
    if v.breakdown_ctr() != 0 {
        return VehicleState::VS_BROKEN;
    }
    if vehicle_base::is_stopped_in_depot(v, ground_vehicles(s)) {
        return VehicleState::VS_IN_DEPOT;
    }
    if vehstatus.test(VehState::Stopped) {
        return VehicleState::VS_STOPPED;
    }
    if v.current_order().is_type(OrderType::OT_LOADING) {
        return VehicleState::VS_AT_STATION;
    }
    VehicleState::VS_RUNNING
}

/// `ScriptVehicle::GetRunningCost`: get the running cost of this vehicle.
pub(crate) fn get_running_cost(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, |v| {
        vehicle_base::get_running_cost(v, script_host::vehicles(s).orders().scheduler()) >> 8
    })
}

/// `ScriptVehicle::GetProfitThisYear`: get the current profit of a vehicle.
pub(crate) fn get_profit_this_year(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, VehicleRef::get_display_profit_this_year)
}

/// `ScriptVehicle::GetProfitLastYear`: get the profit of last year of a vehicle.
pub(crate) fn get_profit_last_year(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id).map_or(-1, VehicleRef::get_display_profit_last_year)
}

/// `ScriptVehicle::GetCurrentValue`: get the current value of a vehicle.
pub(crate) fn get_current_value(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_valid_vehicle(s, vehicle_id).map_or(-1, VehicleRef::value)
}

/// `ScriptVehicle::GetVehicleType` of a valid vehicle.
fn vehicle_type_of(v: VehicleRef) -> VehicleType {
    match v.r#type() {
        GameVehicleType::VEH_ROAD => VehicleType::VT_ROAD,
        GameVehicleType::VEH_TRAIN => VehicleType::VT_RAIL,
        GameVehicleType::VEH_SHIP => VehicleType::VT_WATER,
        GameVehicleType::VEH_AIRCRAFT => VehicleType::VT_AIR,
        _ => VehicleType::VT_INVALID,
    }
}

/// `ScriptVehicle::GetVehicleType`: get the type of vehicle.
pub(crate) fn get_vehicle_type(s: &Services, vehicle_id: VehicleID) -> VehicleType {
    get_valid_vehicle(s, vehicle_id).map_or(VehicleType::VT_INVALID, vehicle_type_of)
}

/// `ScriptVehicle::GetRoadType`: get the `RoadType` of the vehicle.
pub(crate) fn get_road_type(s: &Services, vehicle_id: VehicleID) -> RoadType {
    get_valid_vehicle(s, vehicle_id)
        .filter(|&v| vehicle_type_of(v) == VehicleType::VT_ROAD)
        .map_or(RoadType::ROADTYPE_INVALID, |v| {
            script_road::script_road_type(v.roadtype())
        })
}

/// The sum over the vehicle's whole chain of `amount` of each part that carries `cargo`, as
/// `GetCapacity` and `GetCargoLoad` add it up.
fn sum_of_cargo(
    s: &Services,
    vehicle_id: VehicleID,
    cargo: CargoType,
    amount: impl Fn(VehicleRef) -> u32,
) -> i64 {
    let Some(v) = get_valid_vehicle(s, vehicle_id) else {
        return -1;
    };
    if !is_valid_cargo(cargo) {
        return -1;
    }

    i64::from(
        std::iter::successors(Some(v), |v| v.next())
            .filter(|v| v.cargo_type() == cargo)
            .fold(0_u32, |sum, v| sum.wrapping_add(amount(v))),
    )
}

/// `ScriptVehicle::GetCapacity`: get the maximum amount of a specific cargo the given vehicle
/// can transport.
pub(crate) fn get_capacity(s: &Services, vehicle_id: VehicleID, cargo: CargoType) -> i64 {
    sum_of_cargo(s, vehicle_id, cargo, |v| u32::from(v.cargo_cap()))
}

/// `ScriptVehicle::GetCargoLoad`: get the current amount of a specific cargo the given vehicle
/// is transporting.
#[expect(unsafe_code, reason = "reads the live vehicle's cargo list")]
pub(crate) fn get_cargo_load(s: &Services, vehicle_id: VehicleID, cargo: CargoType) -> i64 {
    // SAFETY: The live vehicle's cargo list; the borrow ends with the read.
    sum_of_cargo(s, vehicle_id, cargo, |v| unsafe {
        (*v.cargo()).stored_count()
    })
}

/// `ScriptVehicle::GetGroupID`: get the group of a given vehicle.
pub(crate) fn get_group_id(s: &Services, vehicle_id: VehicleID) -> GroupID {
    get_primary_vehicle(s, vehicle_id).map_or(GroupID::Invalid, VehicleRef::group_id)
}

/// `ScriptVehicle::IsArticulated`: check if the vehicle is articulated.
pub(crate) fn is_articulated(s: &Services, vehicle_id: VehicleID) -> bool {
    get_valid_vehicle(s, vehicle_id).is_some_and(|v| {
        matches!(
            vehicle_type_of(v),
            VehicleType::VT_ROAD | VehicleType::VT_RAIL
        ) && v.has_articulated_part()
    })
}

/// `ScriptVehicle::HasSharedOrders`: check if the vehicle has shared orders.
pub(crate) fn has_shared_orders(s: &Services, vehicle_id: VehicleID) -> bool {
    get_primary_vehicle(s, vehicle_id)
        .and_then(crate::orders::order_list)
        .is_some_and(|orders| orders.get_num_vehicles() > 1)
}

/// `ScriptVehicle::GetReliability`: get the current reliability of a vehicle.
pub(crate) fn get_reliability(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id)
        .map_or(-1, |v| i64::from(to_percent16(u32::from(v.reliability()))))
}

/// `ScriptVehicle::GetMaximumOrderDistance`: get the maximum allowed distance between two
/// orders for a vehicle.
pub(crate) fn get_maximum_order_distance(s: &Services, vehicle_id: VehicleID) -> i64 {
    get_primary_vehicle(s, vehicle_id)
        .filter(|v| v.r#type() == GameVehicleType::VEH_AIRCRAFT)
        .map_or(0, |v| {
            i64::from(crate::aircraft::Vehicle::from_vehicle(v).cached_max_range_sqr())
        })
}

/// `ScriptVehicle::IsValidVehicle`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_is_valid(s: &Services, vehicle_id: u32) -> u8 {
    u8::from(is_valid_vehicle(s, VehicleID::from_base(vehicle_id)))
}

/// `ScriptVehicle::IsPrimaryVehicle`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_is_primary(s: &Services, vehicle_id: u32) -> u8 {
    u8::from(is_primary_vehicle(s, VehicleID::from_base(vehicle_id)))
}

/// `ScriptVehicle::GetOwner`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_owner(s: &Services, vehicle_id: u32) -> CompanyID {
    get_owner(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetNumWagons`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_num_wagons(s: &Services, vehicle_id: u32) -> i64 {
    get_num_wagons(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetLength`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_length(s: &Services, vehicle_id: u32) -> i64 {
    get_length(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::BuildVehicle`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_build(
    plan: &mut CommandPlan,
    s: &Services,
    depot: u32,
    engine_id: u16,
) -> u8 {
    u8::from(build_vehicle(
        s,
        TileIndex::from_base(depot),
        EngineID::from_base(engine_id),
        plan,
    ))
}

/// `ScriptVehicle::BuildVehicleWithRefit`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_build_with_refit(
    plan: &mut CommandPlan,
    s: &Services,
    depot: u32,
    engine_id: u16,
    cargo: u8,
) -> u8 {
    u8::from(build_vehicle_with_refit(
        s,
        TileIndex::from_base(depot),
        EngineID::from_base(engine_id),
        CargoType::from_base(cargo),
        plan,
    ))
}

/// `ScriptVehicle::GetBuildWithRefitCapacity`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_build_with_refit_capacity(
    s: &Services,
    depot: u32,
    engine_id: u16,
    cargo: u8,
) -> i64 {
    get_build_with_refit_capacity(
        s,
        TileIndex::from_base(depot),
        EngineID::from_base(engine_id),
        CargoType::from_base(cargo),
    )
}

/// `ScriptVehicle::CloneVehicle`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_clone(
    plan: &mut CommandPlan,
    s: &Services,
    depot: u32,
    vehicle_id: u32,
    share_orders: bool,
) -> u8 {
    u8::from(clone_vehicle(
        s,
        TileIndex::from_base(depot),
        VehicleID::from_base(vehicle_id),
        share_orders,
        plan,
    ))
}

/// `ScriptVehicle::MoveWagon`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_move_wagon(
    plan: &mut CommandPlan,
    s: &Services,
    source_vehicle_id: u32,
    source_wagon: i64,
    dest_vehicle_id: i64,
    dest_wagon: i64,
) -> u8 {
    u8::from(move_wagon_internal(
        s,
        (VehicleID::from_base(source_vehicle_id), source_wagon),
        false,
        (dest_vehicle_id, dest_wagon),
        plan,
    ))
}

/// `ScriptVehicle::MoveWagonChain`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_move_wagon_chain(
    plan: &mut CommandPlan,
    s: &Services,
    source_vehicle_id: u32,
    source_wagon: i64,
    dest_vehicle_id: i64,
    dest_wagon: i64,
) -> u8 {
    u8::from(move_wagon_internal(
        s,
        (VehicleID::from_base(source_vehicle_id), source_wagon),
        true,
        (dest_vehicle_id, dest_wagon),
        plan,
    ))
}

/// `ScriptVehicle::GetRefitCapacity`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_refit_capacity(
    s: &Services,
    vehicle_id: u32,
    cargo: u8,
) -> i64 {
    get_refit_capacity(
        s,
        VehicleID::from_base(vehicle_id),
        CargoType::from_base(cargo),
    )
}

/// `ScriptVehicle::RefitVehicle`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_refit(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
    cargo: u8,
) -> u8 {
    u8::from(refit_vehicle(
        s,
        VehicleID::from_base(vehicle_id),
        CargoType::from_base(cargo),
        plan,
    ))
}

/// `ScriptVehicle::SellVehicle`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_sell(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
) -> u8 {
    u8::from(sell_vehicle(s, VehicleID::from_base(vehicle_id), plan))
}

/// `ScriptVehicle::SellWagon`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_sell_wagon(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
    wagon: i64,
) -> u8 {
    u8::from(sell_wagon_internal(
        s,
        VehicleID::from_base(vehicle_id),
        wagon,
        false,
        plan,
    ))
}

/// `ScriptVehicle::SellWagonChain`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_sell_wagon_chain(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
    wagon: i64,
) -> u8 {
    u8::from(sell_wagon_internal(
        s,
        VehicleID::from_base(vehicle_id),
        wagon,
        true,
        plan,
    ))
}

/// `ScriptVehicle::SendVehicleToDepot`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_send_to_depot(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
) -> u8 {
    u8::from(send_vehicle_to_depot(
        s,
        VehicleID::from_base(vehicle_id),
        DepotCommandFlags::EMPTY,
        plan,
    ))
}

/// `ScriptVehicle::SendVehicleToDepotForServicing`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_send_to_depot_for_servicing(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
) -> u8 {
    u8::from(send_vehicle_to_depot(
        s,
        VehicleID::from_base(vehicle_id),
        DepotCommandFlags::from_element(DepotCommandFlag::Service),
        plan,
    ))
}

/// `ScriptVehicle::IsInDepot`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_is_in_depot(s: &Services, vehicle_id: u32) -> u8 {
    u8::from(is_in_depot(s, VehicleID::from_base(vehicle_id)))
}

/// `ScriptVehicle::IsStoppedInDepot`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_is_stopped_in_depot(
    s: &Services,
    vehicle_id: u32,
) -> u8 {
    u8::from(is_stopped_in_depot(s, VehicleID::from_base(vehicle_id)))
}

/// `ScriptVehicle::StartStopVehicle`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_start_stop(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
) -> u8 {
    u8::from(start_stop_vehicle(
        s,
        VehicleID::from_base(vehicle_id),
        plan,
    ))
}

/// `ScriptVehicle::ReverseVehicle`'s plan and the command it is for.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_reverse(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
) -> ReversePlan {
    reverse_vehicle(s, VehicleID::from_base(vehicle_id), plan)
}

/// `ScriptVehicle::SetName`'s plan.
///
/// # Safety
/// `name` is the wrapper's live input.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_set_name(
    plan: &mut CommandPlan,
    s: &Services,
    vehicle_id: u32,
    name: *const TextInput,
) -> u8 {
    // SAFETY: This function's contract.
    let result = set_name(s, VehicleID::from_base(vehicle_id), unsafe { &*name }, plan);
    plan.status(result).base()
}

/// `ScriptVehicle::GetLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_location(s: &Services, vehicle_id: u32) -> u32 {
    get_location(s, VehicleID::from_base(vehicle_id)).base()
}

/// `ScriptVehicle::GetEngineType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_engine_type(s: &Services, vehicle_id: u32) -> u16 {
    get_engine_type(s, VehicleID::from_base(vehicle_id)).base()
}

/// `ScriptVehicle::GetWagonEngineType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_wagon_engine_type(
    s: &Services,
    vehicle_id: u32,
    wagon: i64,
) -> u16 {
    get_wagon_engine_type(s, VehicleID::from_base(vehicle_id), wagon).base()
}

/// `ScriptVehicle::GetUnitNumber`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_unit_number(s: &Services, vehicle_id: u32) -> i64 {
    get_unit_number(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetAge`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_age(s: &Services, vehicle_id: u32) -> i64 {
    get_age(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetWagonAge`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_wagon_age(
    s: &Services,
    vehicle_id: u32,
    wagon: i64,
) -> i64 {
    get_wagon_age(s, VehicleID::from_base(vehicle_id), wagon)
}

/// `ScriptVehicle::GetMaxAge`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_max_age(s: &Services, vehicle_id: u32) -> i64 {
    get_max_age(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetAgeLeft`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_age_left(s: &Services, vehicle_id: u32) -> i64 {
    get_age_left(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetCurrentSpeed`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_current_speed(s: &Services, vehicle_id: u32) -> i64 {
    get_current_speed(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetState`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_state(s: &Services, vehicle_id: u32) -> VehicleState {
    get_state(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetRunningCost`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_running_cost(s: &Services, vehicle_id: u32) -> i64 {
    get_running_cost(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetProfitThisYear`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_profit_this_year(
    s: &Services,
    vehicle_id: u32,
) -> i64 {
    get_profit_this_year(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetProfitLastYear`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_profit_last_year(
    s: &Services,
    vehicle_id: u32,
) -> i64 {
    get_profit_last_year(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetCurrentValue`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_current_value(s: &Services, vehicle_id: u32) -> i64 {
    get_current_value(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetVehicleType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_vehicle_type(
    s: &Services,
    vehicle_id: u32,
) -> VehicleType {
    get_vehicle_type(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetRoadType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_road_type(s: &Services, vehicle_id: u32) -> RoadType {
    get_road_type(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetCapacity`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_capacity(
    s: &Services,
    vehicle_id: u32,
    cargo: u8,
) -> i64 {
    get_capacity(
        s,
        VehicleID::from_base(vehicle_id),
        CargoType::from_base(cargo),
    )
}

/// `ScriptVehicle::GetCargoLoad`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_cargo_load(
    s: &Services,
    vehicle_id: u32,
    cargo: u8,
) -> i64 {
    get_cargo_load(
        s,
        VehicleID::from_base(vehicle_id),
        CargoType::from_base(cargo),
    )
}

/// `ScriptVehicle::GetGroupID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_group_id(s: &Services, vehicle_id: u32) -> u16 {
    get_group_id(s, VehicleID::from_base(vehicle_id)).base()
}

/// `ScriptVehicle::IsArticulated`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_is_articulated(s: &Services, vehicle_id: u32) -> u8 {
    u8::from(is_articulated(s, VehicleID::from_base(vehicle_id)))
}

/// `ScriptVehicle::HasSharedOrders`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_has_shared_orders(
    s: &Services,
    vehicle_id: u32,
) -> u8 {
    u8::from(has_shared_orders(s, VehicleID::from_base(vehicle_id)))
}

/// `ScriptVehicle::GetReliability`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_reliability(s: &Services, vehicle_id: u32) -> i64 {
    get_reliability(s, VehicleID::from_base(vehicle_id))
}

/// `ScriptVehicle::GetMaximumOrderDistance`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_vehicle_maximum_order_distance(
    s: &Services,
    vehicle_id: u32,
) -> i64 {
    get_maximum_order_distance(s, VehicleID::from_base(vehicle_id))
}

#[cfg(test)]
pub(crate) mod tests;
