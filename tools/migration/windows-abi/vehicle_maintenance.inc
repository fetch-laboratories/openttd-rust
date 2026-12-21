#pragma once

#include "rust/newgrf_vehicle_table.h"
#include "trees.inc"
#include "vehicle_tables.inc"
#include "rust/company_identity_ffi.h"
#include "rust/window_ffi.h"
#include "window_type.h"
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"


/* The value the record holds after one decrease and one details dirty, and the renew
 * setting's two results for the owner the company slot returns. */
static void VehicleMaintenanceBoundary()
{
	BindVehicleWindows();
	_vehicle_maintenance_details_dirty = 0;
	static int company_shell;
	auto &maintenance = _vehicle_maintenance_probe;
	static OpenTTDVehicleResolverServices resolver{};
	resolver.index = [](OpenTTDVehicle *) noexcept -> uint32_t { return 7; };
	static OpenTTDCompanyIdentityServices company{};
	company.company = [](uint8_t id) noexcept -> Company * { CHECK(id == 0); return reinterpret_cast<Company *>(&company_shell); };
	company.engine_renew = [](const Company *c) noexcept { CHECK(c == reinterpret_cast<const Company *>(&company_shell)); return false; };
	company.engine_renew_months = [](const Company *c) noexcept -> int16_t { CHECK(c == reinterpret_cast<const Company *>(&company_shell)); return -4; };
	maintenance.company = &company;
	const auto shared = OpenTTDFixtureSharedServices(nullptr, TreeRandom);
	RoadTestTables tables(&shared);
	auto &base = tables.vehicle;
	base.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	OpenTTDVehicle record{};
	record.type = VEH_ROAD;
	record.value = -257;
	record.age = 100;
	record.max_age = 100;
	auto *shell = &record;
	openttd_rust_vehicle_decrease_value(shell, &base);
	const auto *owner = reinterpret_cast<const Company *>(&company_shell);
	CHECK(openttd_rust_vehicle_needs_renew(shell, &base, owner, false));
	CHECK(!openttd_rust_vehicle_needs_renew(shell, &base, owner, true));
	CHECK(_vehicle_maintenance_details_dirty == 1 && record.value == -255);
	maintenance.company = nullptr;
}

/* These initialize the maintenance table consumed by the road and aircraft probes. */
static void VehicleMaintenanceProbes()
{
	VehicleMaintenanceBoundary();
}
ABI_PROBE_FIRST(VehicleMaintenanceProbes);
