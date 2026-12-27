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
/* The groups and their statistics are records of group.rs and a renewal is a stable Rust allocation
 * beside its shell. Vehicle::group_id is a field of the vehicle record. Commands write the caller-owned
 * stack CommandCost they are given. */
struct OpenTTDVehicle;
struct OpenTTDCommandCost;
struct OpenTTDVehicleServices;
struct OpenTTDVehicleSelectionServices;
struct FleetRenewFields;
struct GroupStatistics;
struct RustPoolCore;
struct OpenTTDFleetGroupServices; // In fleet_table.h.
struct OpenTTDFleetTransactionServices; // In fleet_table.h.
const OpenTTDFleetGroupServices &FleetGroupServices();
const OpenTTDFleetTransactionServices &FleetTransactionServices();
extern "C" {
FleetRenewFields *openttd_rust_fleet_renew_create();
void openttd_rust_fleet_renew_destroy(FleetRenewFields *);
RustPoolCore *openttd_rust_group_pool();
const GroupStatistics *openttd_rust_fleet_statistics_get(const OpenTTDFleetGroupServices *, uint8_t, uint16_t, uint8_t);
uint32_t openttd_rust_fleet_sum_engines(const OpenTTDFleetGroupServices *, uint8_t, uint16_t, uint16_t);
uint32_t openttd_rust_fleet_sum_vehicles(const OpenTTDFleetGroupServices *, uint8_t, uint16_t, uint8_t);
uint32_t openttd_rust_fleet_sum_min_age(const OpenTTDFleetGroupServices *, uint8_t, uint16_t, uint8_t);
int64_t openttd_rust_fleet_sum_profit(const OpenTTDFleetGroupServices *, uint8_t, uint16_t, uint8_t);
uint16_t openttd_rust_fleet_replacement(FleetRenewFields *, uint16_t, uint16_t, bool *);
uint8_t openttd_rust_fleet_valid_abi(const OpenTTDFleetTransactionServices *, uint16_t, uint16_t, uint8_t);
extern "C++" inline bool openttd_rust_fleet_valid(const OpenTTDFleetTransactionServices *a0, uint16_t a1, uint16_t a2, uint8_t a3) { return openttd_rust_fleet_valid_abi(a0, a1, a2, a3) != 0; }
}
#endif /* RUST_FLEET_FFI_H */
