/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file subsidy.cpp Handling of subsidies. */

#include "stdafx.h"
#include "company_func.h"
#include "industry.h"
#include "town.h"
#include "news_func.h"
#include "ai/ai.hpp"
#include "station_base.h"
#include "strings_func.h"
#include "window_func.h"
#include "subsidy_base.h"
#include "subsidy_func.h"
#include "core/pool_func.hpp"
#include "core/random_func.hpp"
#include "core/container_func.hpp"
#include "game/game.hpp"
#include "command_func.h"
#include "string_func.h"
#include "tile_cmd.h"
#include "subsidy_cmd.h"
#include "timer/timer.h"
#include "timer/timer_game_economy.h"

#include "table/strings.h"

#include "rust/subsidy_ffi.h"
#include "rust/industry_ffi.h"
#include "rust/company_services.h"
#include "rust/house_ffi.h"
#include "rust/settings_services.h"
#include "rust/services_cargo.h"
#include "rust/services_station.h"
#include "rust/clock_ffi.h"

#include "safeguards.h"

SubsidyPool _subsidy_pool("Subsidy"); ///< Pool for the subsidies.
INSTANTIATE_POOL_METHODS(Subsidy)

/**
 * Get the NewsReference for a subsidy Source.
 * @returns NewsReference.
 */
NewsReference Source::GetNewsReference() const
{
	switch (this->type) {
		case SourceType::Industry: return static_cast<IndustryID>(this->id);
		case SourceType::Town: return static_cast<TownID>(this->id);
		default: NOT_REACHED();
	}
}

/**
 * Get the format string for a subsidy Source.
 * @returns The format string.
 */
StringID Source::GetFormat() const
{
	switch (this->type) {
		case SourceType::Industry: return STR_INDUSTRY_NAME;
		case SourceType::Town: return STR_TOWN_NAME;
		default: NOT_REACHED();
	}
}


/** Perform a full rebuild of the subsidies cache. */
void RebuildSubsidisedSourceAndDestinationCache()
{
	openttd_rust_subsidy_rebuild(&GetRustSubsidyServices());
}


/**
 * Create a new subsidy.
 * @param flags type of operation
 * @param cargo_type CargoType of subsidy.
 * @param src Source.
 * @param dst Destination.
 * @return the cost of this operation or an error
 */
CommandCost CmdCreateSubsidy(DoCommandFlags flags, CargoType cargo_type, Source src, Source dst)
{
	return openttd_rust_subsidy_command(&GetRustSubsidyServices(), flags.base(), cargo_type, src, dst) ? CommandCost() : CMD_ERROR;
}


/** Perform the economy monthly update of open subsidies, and try to create a new one. */

static const IntervalTimer<TimerGameEconomy> _economy_subsidies_monthly({TimerGameEconomy::MONTH, TimerGameEconomy::Priority::SUBSIDY}, RustClockCallback{openttd_rust_clock_subsidy_monthly, &GetRustSubsidyServices()});


/**
 * Tests whether given delivery is subsidised and possibly awards the subsidy to delivering company
 * @param cargo_type type of cargo
 * @param company company delivering the cargo
 * @param src source of cargo
 * @param st station where the cargo is delivered to
 * @return is the delivery subsidised?
 */
bool CheckSubsidised(CargoType cargo_type, CompanyID company, Source src, const Station *st)
{
	return openttd_rust_subsidy_check(&GetRustSubsidyServices(), cargo_type, company.base(), src, RustBaseStationID(st));
}

const OpenTTDSubsidyServices &GetRustSubsidyServices() noexcept
{
	static const OpenTTDSubsidyServices services = {
		.shared = &GetRustSharedServices(), .town = &GetRustTownServices(), .industry = &GetIndustryRustServices(),
		.has_source_flag = [](uint16_t town, PartOfSubsidy part) noexcept { return Town::Get(town)->cache.part_of_subsidy.Test(part); },
		.set_source_flag = [](uint16_t town, PartOfSubsidy part) noexcept { Town::Get(town)->cache.part_of_subsidy.Set(part); },
		.clear_source_flags = [](uint16_t town) noexcept { Town::Get(town)->cache.part_of_subsidy = {}; },
		.valid_source = [](uint16_t town) noexcept { return Town::IsValidID(town); },
		.can_allocate = []() noexcept { return Subsidy::CanAllocateItem(); },
		.allocate = [](CargoType cargo, Source src, Source dst, uint16_t remaining) noexcept { return (new Subsidy(cargo, src, dst, remaining))->index.base(); },
		.destroy = [](uint16_t id) noexcept { delete Subsidy::Get(id); },
		.duration = OpenTTDSubsidyDuration,
		.multiplier = RustSubsidyMultiplier,
		.cargo_valid = OpenTTDCargoSpecValid,
		.manual = OpenTTDManualCargoDistribution,
		.manual_pax = OpenTTDManualPassengerDistribution,
		.any_manual = []() noexcept { return _settings_game.linkgraph.distribution_pax == DT_MANUAL || _settings_game.linkgraph.distribution_mail == DT_MANUAL || _settings_game.linkgraph.distribution_armoured == DT_MANUAL || _settings_game.linkgraph.distribution_default == DT_MANUAL; },
		.dirty = []() noexcept { InvalidateWindowData(WC_SUBSIDIES_LIST, 0); },
		.assert_destination = [](uint16_t town) noexcept { assert(Town::Get(town)->cache.part_of_subsidy.Test(PartOfSubsidy::Destination)); },
	};
	return services;
}
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDSubsidyServices.hpp"
bool CheckAbi_subsidy() { return AbiServicesComplete(GetRustSubsidyServices()); }
