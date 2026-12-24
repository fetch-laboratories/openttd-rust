/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file controller-orders.hpp Live canonical orders for controller boundary fixtures. */
#ifndef OPENTTD_CONTROLLER_ORDERS_HPP
#define OPENTTD_CONTROLLER_ORDERS_HPP
#include "rust/orders_ffi.h"
#include "rust/orders_table.h"
#include "rust/station_command_ffi.h"
#include "rust/station_command_table.h"
#include "rust/vehicle_scheduler_table.h"
#include <memory>
#include <new>

/* A real one-order list lets the production orders owner perform its ordinary
 * update/invalidation/destination calls. Fixtures link the vehicle record's order
 * members to `vehicle` and supply the observable native effects; none replaces
 * ProcessOrders with a test callback. */
struct ControllerOrders {
	std::unique_ptr<OpenTTDVehicleOrderState> vehicle = std::make_unique<OpenTTDVehicleOrderState>();
	std::unique_ptr<OpenTTDOrderListRecord, decltype(&openttd_rust_order_list_delete)> list{openttd_rust_order_list_new(), openttd_rust_order_list_delete};
	OpenTTDConsistState consist{};
	OpenTTDStationCommandServices commands{};
	/** Dispatches a station order's destination by the vehicle's type; a fixture adds its type's leaves. */
	OpenTTDVehicleSchedulerServices scheduler{};
	OpenTTDOrdersLeaves services{};

	/** The list holds `order`, by default a station order. */
	explicit ControllerOrders(const OpenTTDVehicleServices *base, OpenTTDOrder order = {.type = 1, .flags = 0, .dest = 1, .refit_cargo = 254, .wait_time = 0, .travel_time = 0, .max_speed = UINT16_MAX})
	{
		vehicle->current_order.Get() = {.type = 0, .flags = 0, .dest = 0, .refit_cargo = 254, .wait_time = 0, .travel_time = 0, .max_speed = UINT16_MAX};
		vehicle->orders.record = list.get();
		list->num_manual_orders = 1;
		list->num_vehicles = 1;
		openttd_rust_order_vector_insert(&list->orders, 0, &order);
		services.base = base;
		scheduler.vehicle = base;
		services.scheduler = &scheduler;
		services.station_commands = &commands;
		services.invalidate_vehicle_order = [](OpenTTDVehicle *, int32_t) noexcept {};
	}

	/** The list's order at `index`, read and written in place. */
	OpenTTDOrder &OrderAt(size_t index) const { return this->list->orders.data[index]; }
};
#endif /* OPENTTD_CONTROLLER_ORDERS_HPP */
