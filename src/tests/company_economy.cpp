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
#include "../rust/command_cost_table.h"
#include "../rust/command_services_table.h"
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
extern "C" {
OpenTTDCompanyRecord *OPENTTD_RUST_CALL openttd_test_company_new_at(uint8_t index, uint32_t name_1, bool is_ai);
void OPENTTD_RUST_CALL openttd_test_company_delete(OpenTTDCompanyRecord *company);
}
TEST_CASE("Company economy - canonical owner layouts")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-company_economy.inc"
	CHECK(AbiServicesComplete(GetRustCompanyIdentityServices()));
}

/* Native owned-by error encodings; the owned-by error and owner selection are
 * company::control_tests (#736 F). Retires with the native CommandCost string encoding. */
TEST_CASE("Company control - native owned-by error encodings")
{
	REQUIRE(Company::GetNumItems() == 0);
	AutoRestoreBackup<CompanyID> current(_current_company, CompanyID(0));
	AutoRestoreBackup<CompanyID> local(_local_company, CompanyID(0));
	AutoRestoreBackup<GameMode> mode(_game_mode, GM_MENU);
	REQUIRE(Company::CanAllocateItem());
	std::unique_ptr<OpenTTDCompanyRecord, decltype(&openttd_test_company_delete)> company(
		openttd_test_company_new_at(3, STR_SV_UNNAMED, false), openttd_test_company_delete);
	for (CompanyID observer : {CompanyID(0), COMPANY_SPECTATOR}) {
		_local_company = observer;
		for (Owner owner : {CompanyID(3), OWNER_NONE}) {
			auto error = CheckOwnership(owner);
			EncodedString expected;
			if (observer == 0) expected = owner == 3 ? GetEncodedString(STR_ERROR_OWNED_BY, STR_COMPANY_NAME, CompanyID(3)) : GetEncodedString(STR_ERROR_OWNED_BY, STR_COMPANY_SOMEONE, std::monostate{});
			CHECK(error.GetEncodedMessage() == expected);
		}
	}
}

TEST_CASE("Company identity - process-wide colour alias")
{
	AutoRestoreBackup<Colours> colour(_company_colours[CompanyID(0)], _company_colours[CompanyID(0)]);
	CHECK(reinterpret_cast<uint8_t *>(&_company_colours[CompanyID(0)]) == openttd_rust_company_colours());
	std::thread worker([] { _company_colours[CompanyID(0)] = COLOUR_RED; });
	worker.join();
	CHECK(openttd_rust_company_colours()[0] == COLOUR_RED);
}

/* The cash error CheckCompanyHasMoney makes on a native CommandCost, through the cost
 * table's MakeError and SetEncodedMessage; the local-company decision, the money short
 * circuits and subtraction are Rust tests (company::tests, command::money_tests). Retires
 * with the native CommandCost string encoding. */
TEST_CASE("Commands - local cash error encoding")
{
	const auto &cost = GetRustCommandCostServices();
	CommandCost result(EXPENSES_CONSTRUCTION, Money(21));
	cost.make_error(&result, STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY);
	const EncodedString expected = GetEncodedString(STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY, Money(21));
	/* The writer appends the encoded bytes, then a terminator. */
	const auto bytes = EndianBufferWriter<>::FromValue(expected);
	cost.set_encoded_message(&result, {bytes.data(), bytes.size() - 1});
	CHECK(result.Failed());
	CHECK(result.GetErrorMessage() == STR_ERROR_NOT_ENOUGH_CASH_REQUIRES_CURRENCY);
	CHECK(result.GetEncodedMessage() == expected);
}

extern "C" uint8_t openttd_test_command_stack_probe(const OpenTTDCommandCostServices *);
static std::vector<CommandCost *> command_cost_stack;
static bool command_cost_lifo;
TEST_CASE("Command - opaque stack lifetime and moved encoded errors")
{
	const auto &native = GetRustCommandCostServices();
	auto traced = native;
	traced.construct = [](OpenTTDCommandCostStorage *storage) noexcept {
		auto *p = GetRustCommandCostServices().construct(storage); command_cost_stack.push_back(p); return p;
	};
	traced.destroy = [](CommandCost *p) noexcept {
		command_cost_lifo &= !command_cost_stack.empty() && command_cost_stack.back() == p;
		command_cost_stack.pop_back(); GetRustCommandCostServices().destroy(p);
	};
	command_cost_lifo = true;
	CHECK(openttd_test_command_stack_probe(&traced));
	CHECK(command_cost_lifo);
	CHECK(command_cost_stack.empty());
	AutoRestoreBackup<CompanyID> company(_current_company, CompanyID(0)), local(_local_company, CompanyID(0));
	OpenTTDCommandCostStorage first, second;
	auto *a = native.construct(&first), *b = native.construct(&second);
	native.error_param(a, STR_ERROR_LOCAL_AUTHORITY_REFUSES_TO_ALLOW_THIS, UINT16_MAX);
	const auto expected = a->GetEncodedMessage();
	REQUIRE_FALSE(expected.empty());
	native.move_cost(b, a);
	native.destroy(a);
	CHECK(b->GetEncodedMessage() == expected);
	native.destroy(b);
}

TEST_CASE("Engine vehicle info - another type's variant throws", "[rust][engine]")
{
	REQUIRE(Engine::CanAllocateItem());
	std::unique_ptr<Engine> e(new Engine(VEH_ROAD, 0));
	CHECK(&e->VehInfo<RoadVehicleInfo>() == &e->Record().vehicle_info.road);
	CHECK_THROWS_AS(e->VehInfo<RailVehicleInfo>(), std::bad_variant_access);
}
