struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDSharedServices;
/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file fleet_ffi.h Canonical fleet state and typed synchronous control. */
#ifndef RUST_FLEET_FFI_H
#define RUST_FLEET_FFI_H
#include "service_defaults.hpp"
#include "../livery.h"
#include <cstdint>
#include <cstddef>
#include "command_services_ffi.h"
#include "byte_span_ffi.h"
/* The groups and their statistics are records of group.rs and the engine renewals are
 * records of autoreplace_base.rs. Vehicle::group_id is a field of the vehicle record.
 * Commands write the caller-owned stack CommandCost they are given. */
struct OpenTTDVehicle;
struct OpenTTDCommandCost;
struct OpenTTDVehicleServices;
struct OpenTTDVehicleSelectionServices;
struct RustPoolCore;
struct OpenTTDFleetGroupServices; // In fleet_table.h.
struct OpenTTDFleetTransactionServices; // In fleet_table.h.
const OpenTTDFleetGroupServices &FleetGroupServices();
const OpenTTDFleetTransactionServices &FleetTransactionServices();
extern "C" {
RustPoolCore *openttd_rust_engine_renew_pool();
RustPoolCore *openttd_rust_group_pool();
}
#endif /* RUST_FLEET_FFI_H */
