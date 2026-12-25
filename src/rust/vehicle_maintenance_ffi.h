/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_maintenance_ffi.h The services of Rust vehicle maintenance: its tables and `Vehicle::MarkDirty`. */
#ifndef RUST_VEHICLE_MAINTENANCE_FFI_H
#define RUST_VEHICLE_MAINTENANCE_FFI_H
#include "service_defaults.hpp"
#include "vehicle_ffi.h"
#include "services_ffi.h"
struct Company;
struct OpenTTDCompanyRecord;
struct OpenTTDClockServices;
struct OpenTTDCompanyIdentityServices;
struct OpenTTDFleetGroupServices;
struct OpenTTDFleetTransactionServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicleMaintenanceServices {
	const OpenTTDClockServices *clock;
	const OpenTTDCompanyIdentityServices *company;
	const OpenTTDFleetGroupServices *group;
	const OpenTTDSharedServices *shared;
	const OpenTTDFleetTransactionServices *transaction;
};
extern const OpenTTDVehicleMaintenanceServices _rust_vehicle_maintenance_services;
#endif /* RUST_VEHICLE_MAINTENANCE_FFI_H */
