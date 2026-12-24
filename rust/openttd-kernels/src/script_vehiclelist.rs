/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all the vehicles (`script_vehiclelist.cpp`): the list constructors but
//! `ScriptVehicleList`'s, whose iteration the VM drives and stays native. A native constructor
//! passes the list it is building, which no other reference reaches during the call.
//!
//! `ScriptVehicleList_Station`'s mode check, station check and reads of the Squirrel stack stay
//! native too: a read that fails throws, after the checks before it.

use crate::group_type::GroupID;
use crate::order_type::{DestinationID, OrderType};
use crate::orders::OrderView;
use crate::script_companymode;
use crate::script_error::{enforce_company_mode_valid, enforce_deity_or_company_mode_valid};
use crate::script_group::is_valid_group;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_map::is_valid_tile;
use crate::script_vehicle::{VehicleType, get_primary_vehicle};
use crate::script_waypoint::is_valid_waypoint;
use crate::station_type::StationID;
use crate::tile_type::{TileIndex, TileType};
use crate::vehicle::VehicleRef;
use crate::vehicle_type::{VehicleID, VehicleType as GameVehicleType};
use crate::vehiclelist_func::find_vehicles_with_order;

/// `list->AddItem(v->index.base())`.
fn add_vehicle(list: &mut List, v: VehicleRef) {
    list.add_item(i64::from(v.index().base()), 0);
}

/// `FindVehiclesWithOrder` into `list`, over the vehicles of the script's company, or of all
/// companies for a deity, that `veh_pred` takes too.
fn add_vehicles_with_order(
    s: &Services,
    list: &mut List,
    veh_pred: impl Fn(VehicleRef) -> bool,
    ord_pred: impl Fn(OrderView<'_>) -> bool,
) {
    let is_deity = script_companymode::is_deity();
    let owner = script_host::get_company();
    find_vehicles_with_order(
        script_host::vehicles(s).orders(),
        |v| (is_deity || v.owner() == owner) && veh_pred(v),
        ord_pred,
        |v| add_vehicle(list, v),
    );
}

/// `ScriptVehicleList_Station::ScriptVehicleList_Station` after its checks and reads: the
/// vehicles with an order to the valid station `station_id`, of `vehicle_type` where the script
/// gave one.
pub(crate) fn script_vehicle_list_station(
    s: &Services,
    station_id: StationID,
    vehicle_type: Option<i64>,
    list: &mut List,
) {
    let in_range = i64::from(VehicleType::VT_RAIL.to_underlying())
        ..=i64::from(VehicleType::VT_AIR.to_underlying());
    let r#type = match vehicle_type {
        None => None,
        Some(sqtype) if !in_range.contains(&sqtype) => return,
        Some(sqtype) => Some(sqtype),
    };

    add_vehicles_with_order(
        s,
        list,
        |v| r#type.is_none_or(|r#type| i64::from(v.r#type().to_underlying()) == r#type),
        |order| {
            (order.is_type(OrderType::OT_GOTO_STATION)
                || order.is_type(OrderType::OT_GOTO_WAYPOINT))
                && order.get_destination() == station_id
        },
    );
}

/// `ScriptVehicleList_Waypoint::ScriptVehicleList_Waypoint`: create a list of vehicles that have
/// orders to a given waypoint.
pub(crate) fn script_vehicle_list_waypoint(s: &Services, waypoint_id: StationID, list: &mut List) {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return;
    }
    if !is_valid_waypoint(s.command.shared, waypoint_id) {
        return;
    }

    add_vehicles_with_order(
        s,
        list,
        |_| true,
        |order| {
            order.is_type(OrderType::OT_GOTO_WAYPOINT) && order.get_destination() == waypoint_id
        },
    );
}

/// `ScriptVehicleList_Depot::ScriptVehicleList_Depot`: create a list of vehicles that have
/// orders to a given depot.
pub(crate) fn script_vehicle_list_depot(s: &Services, tile: TileIndex, list: &mut List) {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return;
    }
    let world = script_host::world(s);
    if !is_valid_tile(&world, tile) {
        return;
    }

    let depot_index = || {
        DestinationID::from(crate::depot_type::DepotID::from_base((s
            .command
            .shared
            .depot_index)(
            tile.base()
        )))
    };
    let (r#type, dest) = match world.kind(tile) {
        TileType::MP_STATION => {
            // Aircraft
            if !world.is_airport(tile) {
                return;
            }
            (
                GameVehicleType::VEH_AIRCRAFT,
                DestinationID::from(world.get_station_index(tile)),
            )
        }

        TileType::MP_RAILWAY => {
            if !world.is_rail_depot(tile) {
                return;
            }
            (GameVehicleType::VEH_TRAIN, depot_index())
        }

        TileType::MP_ROAD => {
            if !world.is_road_depot(tile) {
                return;
            }
            (GameVehicleType::VEH_ROAD, depot_index())
        }

        TileType::MP_WATER => {
            if !world.is_ship_depot(tile) {
                return;
            }
            (GameVehicleType::VEH_SHIP, depot_index())
        }

        // No depot
        _ => return,
    };

    add_vehicles_with_order(
        s,
        list,
        |v| v.r#type() == r#type,
        |order| order.is_type(OrderType::OT_GOTO_DEPOT) && order.get_destination() == dest,
    );
}

/// `ScriptVehicleList_SharedOrders::ScriptVehicleList_SharedOrders`: create a list of vehicles
/// that share orders with a given vehicle.
pub(crate) fn script_vehicle_list_shared_orders(
    s: &Services,
    vehicle_id: VehicleID,
    list: &mut List,
) {
    let Some(v) = get_primary_vehicle(s, vehicle_id) else {
        return;
    };

    let mut v = crate::orders::first_shared(v);
    while let Some(shared) = v {
        add_vehicle(list, shared);
        v = crate::orders::next_shared(shared);
    }
}

/// `ScriptList::FillList<Vehicle>` over the primary vehicles of the script's company that
/// `item_filter` takes.
fn add_primary_vehicles(s: &Services, list: &mut List, item_filter: impl Fn(VehicleRef) -> bool) {
    let owner = script_host::get_company();
    for v in crate::vehicle_base::vehicles(s.command.shared) {
        if v.owner() == owner && v.is_primary_vehicle() && item_filter(v) {
            add_vehicle(list, v);
        }
    }
}

/// `ScriptVehicleList_Group::ScriptVehicleList_Group`: create a list of vehicles that are in a
/// given group.
pub(crate) fn script_vehicle_list_group(s: &Services, group_id: GroupID, list: &mut List) {
    if !enforce_company_mode_valid(s.command.shared) {
        return;
    }
    if !is_valid_group(s.command.shared, group_id) {
        return;
    }

    add_primary_vehicles(s, list, |v| v.group_id() == group_id);
}

/// `ScriptVehicleList_DefaultGroup::ScriptVehicleList_DefaultGroup`: create a list of vehicles
/// that are in the default group.
pub(crate) fn script_vehicle_list_default_group(
    s: &Services,
    vehicle_type: VehicleType,
    list: &mut List,
) {
    if !enforce_company_mode_valid(s.command.shared) {
        return;
    }
    // `vehicle_type < ScriptVehicle::VT_RAIL` is never true of the unsigned enum.
    if vehicle_type.to_underlying() > VehicleType::VT_AIR.to_underlying() {
        return;
    }

    add_primary_vehicles(s, list, |v| {
        u32::from(v.r#type().to_underlying()) == vehicle_type.to_underlying()
            && v.group_id() == GroupID::DEFAULT_GROUP
    });
}

/// [`script_vehicle_list_station`] for the native constructor; `vehicle_type` counts only with
/// `has_vehicle_type`.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_list_station(
    s: &Services,
    list: *mut List,
    station_id: u16,
    has_vehicle_type: bool,
    vehicle_type: i64,
) {
    script_vehicle_list_station(
        s,
        StationID::from_base(station_id),
        has_vehicle_type.then_some(vehicle_type),
        // SAFETY: The caller's contract.
        unsafe { &mut *list },
    );
}

/// [`script_vehicle_list_waypoint`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_list_waypoint(
    s: &Services,
    list: *mut List,
    waypoint_id: u16,
) {
    // SAFETY: The caller's contract.
    script_vehicle_list_waypoint(s, StationID::from_base(waypoint_id), unsafe { &mut *list });
}

/// [`script_vehicle_list_depot`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_list_depot(
    s: &Services,
    list: *mut List,
    tile: u32,
) {
    // SAFETY: The caller's contract.
    script_vehicle_list_depot(s, TileIndex::from_base(tile), unsafe { &mut *list });
}

/// [`script_vehicle_list_shared_orders`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_list_shared_orders(
    s: &Services,
    list: *mut List,
    vehicle_id: u32,
) {
    // SAFETY: The caller's contract.
    script_vehicle_list_shared_orders(s, VehicleID::from_base(vehicle_id), unsafe { &mut *list });
}

/// [`script_vehicle_list_group`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_list_group(
    s: &Services,
    list: *mut List,
    group_id: u16,
) {
    // SAFETY: The caller's contract.
    script_vehicle_list_group(s, GroupID::from_base(group_id), unsafe { &mut *list });
}

/// [`script_vehicle_list_default_group`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_vehicle_list_default_group(
    s: &Services,
    list: *mut List,
    vehicle_type: VehicleType,
) {
    // SAFETY: The caller's contract.
    script_vehicle_list_default_group(s, vehicle_type, unsafe { &mut *list });
}
