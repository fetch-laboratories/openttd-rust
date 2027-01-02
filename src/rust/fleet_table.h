/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fleet_table.h The group and autoreplace service tables C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_FLEET_TABLE_H
#define RUST_FLEET_TABLE_H
#include "fleet_ffi.h"
#include "service_defaults.hpp"

struct OpenTTDFleetGroupServices {
	/* Tables. */
	const OpenTTDVehicleSelectionServices *(*selection)() noexcept OPENTTD_SERVICE_DEFAULT(selection);
	const OpenTTDSharedServices *shared = nullptr;
	const OpenTTDVehicleServices *vehicles;
};
struct OpenTTDVehicleBuildServices;
#include "abi-table-fleet_transaction.h"
#endif /* RUST_FLEET_TABLE_H */
