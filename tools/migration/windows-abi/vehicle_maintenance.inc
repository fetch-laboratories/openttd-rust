#pragma once

#include "rust/newgrf_vehicle_table.h"
#include "trees.inc"
#include "vehicle_tables.inc"
#include "rust/company_identity_ffi.h"
#include "rust/window_ffi.h"
#include "window_type.h"
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"


/* The member slots' calls: one value store and one details dirty, and the renew setting's
 * two results for the owner the company slot returns. */
static void VehicleMaintenanceBoundary()
{
	BindVehicleWindows();
	static size_t values;
	values = _vehicle_maintenance_details_dirty = 0;
	static int company_shell;
	auto &maintenance = _vehicle_maintenance_probe;
	static OpenTTDVehicleResolverServices resolver{};
	resolver.value = [](OpenTTDVehicle *) noexcept { return int64_t{-257}; };
	resolver.index = [](OpenTTDVehicle *) noexcept -> uint32_t { return 7; };
	resolver.age = [](OpenTTDVehicle *) noexcept -> int32_t { return 100; };
	resolver.max_age = [](OpenTTDVehicle *) noexcept -> int32_t { return 100; };
	maintenance.set_value = [](OpenTTDVehicle *, int64_t value) noexcept { CHECK(value == -255); values++; };
	/* Company 0 alone in the company pool: autorenew off, four months early. */
	static OpenTTDCompanyRecord *owner = openttd_rust_company_record_new();
	owner->shell = reinterpret_cast<Company *>(&company_shell);
	owner->index = CompanyID(0);
	owner->settings.engine_renew = false;
	owner->settings.engine_renew_months = -4;
	static RustPoolSlot slot{&company_shell, owner};
	static RustPoolDescriptor pool{};
	pool.slots = {&slot, 1, 0};
	pool.first_unused = pool.items = 1;
	pool.max_size = MAX_COMPANIES;
	static const RustPoolDescriptor *const pool_address = &pool;
	static OpenTTDCompanyIdentityServices company{};
	company.pool = &pool_address;
	maintenance.company = &company;
	const auto shared = OpenTTDFixtureSharedServices(nullptr, TreeRandom);
	RoadTestTables tables(&shared);
	auto &base = tables.vehicle;
	base.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	OpenTTDVehicle record{};
	record.type = VEH_ROAD;
	auto *shell = &record;
	openttd_rust_vehicle_decrease_value(shell, &base);
	CHECK(openttd_rust_vehicle_needs_renew(shell, &base, owner, false));
	CHECK(!openttd_rust_vehicle_needs_renew(shell, &base, owner, true));
	CHECK(_vehicle_maintenance_details_dirty == 1 && values == 1);
	maintenance.company = nullptr;
}

/* These initialize the maintenance table consumed by the road and aircraft probes. */
static void VehicleMaintenanceProbes()
{
	VehicleMaintenanceBoundary();
}
ABI_PROBE_FIRST(VehicleMaintenanceProbes);
