/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_transaction_ffi.h Common vehicle transaction owner boundary. */
#ifndef RUST_VEHICLE_TRANSACTION_FFI_H
#define RUST_VEHICLE_TRANSACTION_FFI_H
#include "byte_span_ffi.h"
#include "command_services_ffi.h"
#include "fleet_ffi.h"
#include "services_ffi.h"
#include "station_service_ffi.h"

struct Vehicle;
struct Order;
struct OpenTTDVehicle;
struct OpenTTDVehicleServices;
#include "abi-table-vehicle_transaction.h"
struct OpenTTDOrdersLeaves;
struct OpenTTDVehicleCommonServices {
	const OpenTTDVehicleTransactionServices *base;
	const OpenTTDFleetTransactionServices *transactions;
	const OpenTTDVehicleServices *vehicles;
	const OpenTTDOrdersLeaves *orders;
};
struct OpenTTDVehicleMassServices {
	const OpenTTDVehicleCommonServices *common;
	const OpenTTDVehicleSelectionServices *selection;
};
const OpenTTDVehicleCommonServices &GetRustVehicleCommonServices() noexcept;
const OpenTTDVehicleMassServices &GetVehicleMassServices() noexcept;
const OpenTTDVehicleSelectionServices &GetRustVehicleSelectionServices() noexcept;
const OpenTTDVehicleTransactionServices &GetRustVehicleTransactionServices() noexcept;
#endif /* RUST_VEHICLE_TRANSACTION_FFI_H */
