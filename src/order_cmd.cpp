/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file order_cmd.cpp Handling of orders. */

#include "stdafx.h"
#include "debug.h"
#include "command_func.h"
#include "company_func.h"
#include "strings_func.h"
#include "vehicle_func.h"
#include "aircraft.h"
#include "roadveh.h"
#include "station_base.h"
#include "waypoint_base.h"
#include "company_base.h"
#include "order_backup.h"
#include "cheat_type.h"
#include "order_cmd.h"
#include "train_cmd.h"
#include "timetable_cmd.h"
#include "group_cmd.h"
#include "network/network.h"
#include "network/network_func.h"

#include "table/strings.h"

#include "safeguards.h"

/* DestinationID must be at least as large as every these below, because it can
 * be any of them
 */
static_assert(sizeof(DestinationID) >= sizeof(DepotID));
static_assert(sizeof(DestinationID) >= sizeof(StationID));

#include "rust/environment_services.h"
#include "rust/vehicle_services.h"
#include "rust/orders_table.h"
#include "rust/services_station.h"
#include "rust/station_command_ffi.h"
#include "rust/engine_services.h"
#include "rust/vehicle_ffi.h"
#include "rust/vehicle_transaction_ffi.h"
static_assert(sizeof(VehicleFlags) == sizeof(uint16_t) && alignof(VehicleFlags) == alignof(uint16_t));
static_assert(sizeof(GroupID) == sizeof(uint16_t) && alignof(GroupID) == alignof(uint16_t));
static_assert(sizeof(TileIndex) == sizeof(uint32_t) && alignof(TileIndex) == alignof(uint32_t));
static_assert(std::is_trivially_copyable_v<VehicleFlags> && std::is_trivially_destructible_v<VehicleFlags>);
static_assert(std::is_trivially_destructible_v<GroupID>);
static_assert(std::is_trivially_destructible_v<TileIndex>);

static const OpenTTDOrdersLeaves _rust_orders_leaves{
	.allocate_list = []() noexcept { return (new OrderList())->record.get(); },
	.allocate_list_at = [](uint16_t index) noexcept { return (new (OrderListID(index)) OrderList())->record.get(); },
	.base = &GetRustVehicleServices(),
	.delete_list = [](NativeOrderList *list) noexcept { delete reinterpret_cast<OrderList *>(list); },
	.pool = &_orderlist_pool.descriptor,
	.scheduler = &GetRustVehicleSchedulerServices(),
	.station_commands = &GetRustStationCommandServices(),
	.vehicle_transactions = &GetRustVehicleTransactionServices(),
};
const OpenTTDOrdersLeaves &GetRustOrdersLeaves() { return _rust_orders_leaves; }


OrderListPool _orderlist_pool("OrderList");

/**
 * Makes this order a Loading order.
 * @param ordered is this an ordered stop?
 */
void Order::MakeLoading(bool ordered)
{
	openttd_rust_order_loading(this, ordered);
}

/**
 * Makes this order an implicit order.
 * @param destination the station to go to.
 */
void Order::MakeImplicit(StationID destination)
{
	openttd_rust_order_implicit(this, destination.base());
}

/**
 * Recomputes everything.
 * @param chain first order in the chain
 * @param v one of vehicle that is using this orderlist
 */
void OrderList::Initialize(Vehicle *v)
{
	openttd_rust_list_init(this->record.get(), RustVehicle(v));
}

/**
 * Insert a new order into the order chain.
 * @param new_order is the order to insert into the chain.
 * @param index is the position where the order is supposed to be inserted.
 */
void OrderList::InsertOrderAt(Order &&order, VehicleOrderID index)
{
	openttd_rust_list_insert(this->record.get(), &order, index, &_rust_orders_leaves);
}

/**
 * Get the distance between two orders of a vehicle. Conditional orders are resolved
 * and the bigger distance of the two order branches is returned.
 * @param prev Origin order.
 * @param cur Destination order.
 * @param v The vehicle to get the distance for.
 * @param conditional_depth Internal param for resolving conditional orders.
 * @return Maximum distance between the two orders.
 */
uint GetOrderDistance(VehicleOrderID prev, VehicleOrderID cur, const Vehicle *v, int conditional_depth)
{
	return openttd_rust_order_distance(prev, cur, RustVehicle(v), conditional_depth, &GetRustOrdersLeaves());
}

/**
 * Insert a new order but skip the validation.
 * @param v       The vehicle to insert the order to.
 * @param new_o   The new order.
 * @param sel_ord The position the order should be inserted at.
 */
void InsertOrder(Vehicle *v, Order &&new_o, VehicleOrderID sel_ord)
{
	openttd_rust_insert_order(RustVehicle(v), &new_o, sel_ord, &GetRustOrdersLeaves());
}


/**
 * Removes an order from all vehicles. Triggers when, say, a station is removed.
 * @param type The type of the order (OT_GOTO_[STATION|DEPOT|WAYPOINT]).
 * @param destination The destination. Can be a StationID, DepotID or WaypointID.
 * @param hangar Only used for airports in the destination.
 *               When false, remove airport and hangar orders.
 *               When true, remove either airport or hangar order.
 */
void RemoveOrderFromAllVehicles(OrderType type, DestinationID destination, bool hangar)
{
	openttd_rust_remove_destination(type, destination.base(), hangar, &GetRustOrdersLeaves());
}


#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDOrdersLeaves.hpp"
bool CheckAbi_order_cmd() { return AbiServicesComplete(_rust_orders_leaves); }
