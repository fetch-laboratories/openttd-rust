/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fleet_table.h The group service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_FLEET_TABLE_H
#define RUST_FLEET_TABLE_H
#include "fleet_ffi.h"
#include "service_defaults.hpp"

struct RustPoolDescriptor;
/* A group pool lookup's step: the shell, its Rust owner, its statistics' owner and its index; null for no group. */
struct Group;
struct EngineRenew;
struct FleetGroupFields;
struct FleetStatisticsFields;
struct FleetRenewFields;
struct OpenTTDFleetGroupRecord { Group *shell; FleetGroupFields *group; FleetStatisticsFields *statistics; uint16_t index; };
struct OpenTTDFleetGroupServices {
	/* Tables. */
	const OpenTTDVehicleSelectionServices *(*selection)() noexcept OPENTTD_SERVICE_DEFAULT(selection);
	const OpenTTDSharedServices *shared = nullptr;
	const OpenTTDVehicleServices *vehicles;
	/* Group pool. */
	bool (*group_can_allocate)() noexcept OPENTTD_SERVICE_DEFAULT(group_can_allocate);
	void (*group_delete)(Group *shell) noexcept OPENTTD_SERVICE_DEFAULT(group_delete);
	OpenTTDFleetGroupRecord (*group_get)(uint16_t index) noexcept OPENTTD_SERVICE_DEFAULT(group_get);
	OpenTTDFleetGroupRecord (*group_get_if_valid)(uint16_t index) noexcept OPENTTD_SERVICE_DEFAULT(group_get_if_valid);
	OpenTTDFleetGroupRecord (*group_new)(uint8_t owner, uint8_t vt) noexcept OPENTTD_SERVICE_DEFAULT(group_new);
	OpenTTDFleetGroupRecord (*next_group)(uint32_t from) noexcept OPENTTD_SERVICE_DEFAULT(next_group);
	/* GroupStatistics. */
	FleetStatisticsFields * (*group_statistics_get)(uint8_t company, uint16_t id_g, uint8_t type) noexcept OPENTTD_SERVICE_DEFAULT(group_statistics_get);
	/* EngineRenew pool. */
	void (*renew_delete)(EngineRenew *shell) noexcept OPENTTD_SERVICE_DEFAULT(renew_delete);
	FleetRenewFields * (*renew_new)() noexcept OPENTTD_SERVICE_DEFAULT(renew_new);
	FleetRenewFields * (*renew_new_at)(uint16_t index) noexcept OPENTTD_SERVICE_DEFAULT(renew_new_at);
	const RustPoolDescriptor *const *renew_pool; ///< `&_enginerenew_pool.descriptor`.
	/* Vehicle members. */
	bool (*is_engine_countable)(OpenTTDVehicle *v) noexcept OPENTTD_SERVICE_DEFAULT(is_engine_countable);
};
#endif /* RUST_FLEET_TABLE_H */
