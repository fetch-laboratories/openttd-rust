/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fleet_table.h The group service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_FLEET_TABLE_H
#define RUST_FLEET_TABLE_H
#include "fleet_ffi.h"
#include "service_defaults.hpp"

struct RustPoolDescriptor;
struct EngineRenew;
struct FleetRenewFields;
struct OpenTTDFleetGroupServices {
	/* Tables. */
	const OpenTTDVehicleSelectionServices *(*selection)() noexcept OPENTTD_SERVICE_DEFAULT(selection);
	const OpenTTDSharedServices *shared = nullptr;
	const OpenTTDVehicleServices *vehicles;
	/* EngineRenew pool. */
	void (*renew_delete)(EngineRenew *shell) noexcept OPENTTD_SERVICE_DEFAULT(renew_delete);
	FleetRenewFields * (*renew_new)() noexcept OPENTTD_SERVICE_DEFAULT(renew_new);
	FleetRenewFields * (*renew_new_at)(uint16_t index) noexcept OPENTTD_SERVICE_DEFAULT(renew_new_at);
	const RustPoolDescriptor *const *renew_pool; ///< `&_enginerenew_pool.descriptor`.
	/* Vehicle members. */
	bool (*is_engine_countable)(OpenTTDVehicle *v) noexcept OPENTTD_SERVICE_DEFAULT(is_engine_countable);
};
#endif /* RUST_FLEET_TABLE_H */
