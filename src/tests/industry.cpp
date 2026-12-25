/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry.cpp Industry registry, generation and resolver checks, and native ABI checks. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../industry.h"
#include "abi_layout.hpp"
#include "../rust/industry_generation_adapter.hpp"
#include "../rust/industry_lifecycle_table.h"
#include "../rust/industry_table.h"
#include "../rust/industry_definition_ffi.h"
#include "../rust/industry_resolver_ffi.h"
#include "../rust/newgrf_global_ffi.h"
#include "../rust/newgrf_spritegroup_table.h"
#include "../industrytype.h"
#include "../core/backup_type.hpp"
#include "../economy_func.h"
#include "../settings_type.h"
static_assert(sizeof(CargoArray::value_type) == sizeof(uint32_t) && sizeof(CargoTypes) == sizeof(uint64_t));
static_assert(std::is_trivially_destructible_v<TileArea>);
static_assert(sizeof(IndustryID) == sizeof(uint16_t) && alignof(IndustryID) == alignof(uint16_t));
static_assert(sizeof(Owner) == sizeof(uint8_t) && alignof(Owner) == alignof(uint8_t));
static_assert(sizeof(Colours) == sizeof(uint8_t));
static_assert(sizeof(TimerGameCalendar::Date) == sizeof(int32_t));

TEST_CASE("Industry - canonical native layouts")
{
	ABI_LAYOUT_CHECK;
/* SubstituteGRFFileProps derives from a base with fields, so offsetof is conditionally supported;
 * no base has tail padding, so Itanium and MSVC agree on its layout. */
#if defined(__GNUC__)
#	pragma GCC diagnostic push
#	pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
#include "abi-layout-industry.inc"
#include "abi-layout-industry_spec.inc"
#if defined(__GNUC__)
#	pragma GCC diagnostic pop
#endif

	REQUIRE(HISTORY_RECORDS == 61);
	REQUIRE(sizeof(IndustryProducedHistory) == 4);
	REQUIRE(sizeof(IndustryAcceptedHistory) == 4);
	REQUIRE(sizeof(TimerGameEconomy::Year) == sizeof(int32_t));
	REQUIRE(sizeof(TimerGameEconomy::Date) == sizeof(int32_t));
	REQUIRE(sizeof(IndustryControlFlags) == sizeof(uint8_t));
}
TEST_CASE("Industry - native generation handoff retains named cancellation")
{
	OpenTTDIndustryGenerationContext context;
	CHECK(RunGenerationProgress(&context, [] { }));
	CHECK(context.cancellation == nullptr);
	CHECK_FALSE(RunGenerationProgress(&context, [] { throw AbortGenerateWorldSignal(); }));
	REQUIRE(context.cancellation != nullptr);
	bool aborted = false;
	try { std::rethrow_exception(context.cancellation); }
	catch (AbortGenerateWorldSignal &) { aborted = true; }
	CHECK(aborted);
}

#include "../newgrf_storage.h"
TEST_CASE("NewGRF storage canonical aliases", "[industry][storage]")
{
	OldPersistentStorage legacy;
	CHECK(legacy.storage.data() == openttd_rust_storage16_data(legacy.rust_storage));
	ABI_LAYOUT_CHECK;
#include "abi-layout-storage.inc"
#include "abi-layout-spritegroup.inc"
	legacy.storage[15] = -7;
	CHECK(legacy.GetValue(15) == -7);
	CHECK(legacy.GetValue(16) == 0);
	legacy.StoreValue(15, 4);
	CHECK(legacy.GetValue(15) == 4);
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_GAMELOOP, true);
	CHECK(legacy.GetValue(15) == -7);
}

TEST_CASE("Industry - specification price widths and saturation")
{
	IndustrySpec spec{};
	spec.life_type = {IndustryLifeType::Organic};
	Backup<uint8_t> setting(_settings_game.construction.raw_industry_construction, 1);
	for (Money price : {Money(INT64_MIN), Money(-12345), Money(0), Money(12345), Money(INT64_MAX)}) {
		Backup<Money> raw(_price[PR_BUILD_INDUSTRY_RAW], price);
		for (uint8_t multiplier : {uint8_t(0), uint8_t(1), uint8_t(255)}) {
			spec.cost_multiplier = multiplier;
			CHECK(GetConstructionCost(&spec) == ((price * multiplier) >> 8));
		}
	}
}
