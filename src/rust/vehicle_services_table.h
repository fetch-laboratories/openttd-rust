/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_services_table.h The base and ground vehicle service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_VEHICLE_SERVICES_TABLE_H
#define RUST_VEHICLE_SERVICES_TABLE_H
#include "vehicle_ffi.h"

enum VehicleSoundEvent : uint8_t;
#include "abi-table-vehicle_services.h"
struct OpenTTDGroundPhysicsServices;
struct OpenTTDGroundServices {
	const OpenTTDGroundPhysicsServices *physics;
};
#endif /* RUST_VEHICLE_SERVICES_TABLE_H */
