/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file service_tables.cpp Production table completeness and typed default contracts. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../rust/services_ffi.h"
#include "../rust/shared_services_table.h"
#include "../rust/service_table_check.hpp"
#include "../company_type.h"
#include "../core/geometry_type.hpp"
#include "../newgrf_text_type.h"
#include "../settings_type.h"
#include "../rust/settings_ffi.h"
#include "../rust/settings_table_ffi.h"
#include "../rust/newgrf_vehicle_table.h"
#include "../rust/landscape_command_ffi.h"
#include "../rust/landscape_generation_table.h"
#include "../rust/landscape_loop_ffi.h"
#include "../rust/movement_ffi.h"
#include "../rust/object_resolver_table.h"
#include "../rust/session_ffi.h"
#include "../rust/snow_line_ffi.h"
#include "../rust/world_generation_ffi.h"
#include "../rust/vehicle_maintenance_ffi.h"
#include "../rust/vehicle_scheduler_table.h"
#include "../rust/vehicle_services.h"
#include "../rust/vehicle_services_table.h"
#include "abi-visit-OpenTTDVehicleResolverServices.hpp"
#include "abi-visit-OpenTTDVehicleSchedulerServices.hpp"
#include "abi_layout.hpp"
static_assert(!OPENTTD_SERVICE_RETURN_TYPE<CompanyID>);
static_assert(!OPENTTD_SERVICE_RETURN_TYPE<GRFStringID>);
/* Every production unit that defines CheckAbi_<unit>() for its callback tables. */
#define OPENTTD_ABI_CHECKED_UNITS(X) \
	X(afterload) \
	X(animated_tile) \
	X(blitter) \
	X(industry_cmd) \
	X(town_cmd) \
	X(station_cmd) \
	X(road_cmd) \
	X(order_cmd) \
	X(tree_cmd) \
	X(economy) \
	X(ship_cmd) \
	X(group_cmd) \
	X(vehicle) \
	X(vehicle_cmd) \
	X(vehiclelist) \
	X(viewport) \
	X(rust_window) \
	X(window_openers) \
	X(widget) \
	X(window) \
	X(engine) \
	X(engine_capabilities) \
	X(aircraft_cmd) \
	X(roadveh_cmd) \
	X(services) \
	X(vehicle_services) \
	X(ground_physics) \
	X(company_adapter) \
	X(crash_log) \
	X(driver) \
	X(command_post) \
	X(autoreplace_cmd) \
	X(network_client) \
	X(network_command) \
	X(network_connection) \
	X(network_content) \
	X(network_crypto) \
	X(network_dispatch) \
	X(network_frame) \
	X(network_lifecycle) \
	X(network_survey) \
	X(network_tcp) \
	X(tcp_connect) \
	X(packet) \
	X(landscape) \
	X(fios) \
	X(genworld) \
	X(gfxinit) \
	X(session) \
	X(startup) \
	X(object_cmd) \
	X(spritegroup) \
	X(console) \
	X(process) \
	X(grf_loading) \
	X(screenshot) \
	X(settings) \
	X(script_instance) \
	X(script_scanner)
#define OPENTTD_DECLARE_ABI_CHECK(unit) extern bool CheckAbi_##unit();
OPENTTD_ABI_CHECKED_UNITS(OPENTTD_DECLARE_ABI_CHECK)
#ifdef _WIN32
OPENTTD_DECLARE_ABI_CHECK(gfx_layout_native)
OPENTTD_DECLARE_ABI_CHECK(native_fontcache)
#endif

TEST_CASE("Rust ABI - actual production callback tables are complete")
{
#define OPENTTD_CHECK_ABI(unit) CHECK(CheckAbi_##unit());
	OPENTTD_ABI_CHECKED_UNITS(OPENTTD_CHECK_ABI)
#ifdef _WIN32
	OPENTTD_CHECK_ABI(gfx_layout_native)
	OPENTTD_CHECK_ABI(native_fontcache)
#endif
}
TEST_CASE("Rust ABI - omitted and explicit null callbacks fail completeness")
{
	static_assert(std::is_standard_layout_v<OpenTTDVehicleSchedulerServices>);
	static_assert(std::is_trivially_copyable_v<OpenTTDVehicleSchedulerServices>);
	OpenTTDVehicleSchedulerServices table{};
	CHECK_FALSE(AbiServicesComplete(table));
	table.new_vehicle_at = [](uint8_t, uint32_t) noexcept -> OpenTTDVehicle * { return nullptr; };
	CHECK(AbiServicesComplete(table));
	table.new_vehicle_at = nullptr;
	CHECK_FALSE(AbiServicesComplete(table));
}
TEST_CASE("Rust ABI - setting callback records")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-settings.inc"
}
TEST_CASE("Base vehicle scheduler - consumed boundary layouts")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-scheduler.inc"
}
TEST_CASE("Vehicle maintenance consumed native ABI")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-maintenance.inc"
}
TEST_CASE("Vehicle resolver - boundary layouts and complete service table")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-vehicle_resolver.inc"
	CHECK(AbiServicesComplete(GetRustVehicleResolverServices()));
}
TEST_CASE("Rust ABI - map, landscape, world generation and session records")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-landscape.inc"
#include "abi-layout-map.inc"
#include "abi-layout-genworld.inc"
#include "abi-layout-session.inc"
}
