/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
/** @file company_economy.cpp Native company layouts, network gaps and startup continuations. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../3rdparty/fmt/format.h"
#include "../company_func.h"
#include "../autoreplace_base.h"
#include "../company_base.h"
#include "../engine_base.h"
#include "../economy_type.h"
#include "abi_layout.hpp"
#include "../rust/company_adapter.h"
#include "../rust/company_identity_ffi.h"
#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDCompanyIdentityServices.hpp"
#include <thread>
#include "../rust/tile_owner_services.h"
#include "../rust/command_services.h"
#include "../rust/command_services_table.h"
#include "../rust/fleet_table.h"
#include "../core/backup_type.hpp"
#include "../strings_func.h"
#include "../table/strings.h"
#include "../road.h"
#include "../settings_type.h"
#include "../tile_map.h"
#include "../openttd.h"
#include "../script/api/script_object.hpp"
#include "../window_func.h"
#include "../safeguards.h"
TEST_CASE("Company economy - canonical owner layouts")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-company_economy.inc"
#include "abi-layout-fleet.inc"
	CHECK(AbiServicesComplete(GetRustCompanyIdentityServices()));
}

TEST_CASE("Company identity - process-wide colour alias")
{
	AutoRestoreBackup<Colours> colour(_company_colours[CompanyID(0)], _company_colours[CompanyID(0)]);
	CHECK(reinterpret_cast<uint8_t *>(&_company_colours[CompanyID(0)]) == openttd_rust_company_colours());
	std::thread worker([] { _company_colours[CompanyID(0)] = COLOUR_RED; });
	worker.join();
	CHECK(openttd_rust_company_colours()[0] == COLOUR_RED);
}

TEST_CASE("Engine vehicle info - another type's variant throws", "[rust][engine]")
{
	REQUIRE(Engine::CanAllocateItem());
	std::unique_ptr<Engine> e(new Engine(VEH_ROAD, 0));
	CHECK(&e->VehInfo<RoadVehicleInfo>() == &e->Record().vehicle_info.road);
	CHECK_THROWS_AS(e->VehInfo<RailVehicleInfo>(), std::bad_variant_access);
}
