/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file oldloader.cpp Functions for handling of TTO/TTD/TTDP savegames. */

#include "../stdafx.h"
#include "../debug.h"
#include "../strings_type.h"
#include "../fileio_func.h"
#include "saveload_internal.h"

#include "table/strings.h"

#include "../rust/clock_ffi.h"
#include "../rust/engine_ffi.h"
#include "../rust/oldloader_table.h"
#include "../rust/services_ffi.h"
#include "../rust/signs_ffi.h"
#include "../rust/town_command_ffi.h"
#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDOldLoaderServices.hpp"

#include "../safeguards.h"

static_assert(SGT_TTD == 0 && SGT_TTDP1 == 1 && SGT_TTDP2 == 2 && SGT_TTO == 4 && SGT_INVALID == 0xFF);
static_assert(std::is_same_v<StringID, uint32_t> && STR_NULL == 0);

extern const OpenTTDDateAddresses _sl_date_addresses;

static const OpenTTDOldLoaderServices &GetRustOldLoaderServices() noexcept
{
	static const OpenTTDOldLoaderServices services{
		.clock = &GetRustClockServices(),
		.date_addresses = &_sl_date_addresses,
		.engines = &EngineServices(),
		.savegame_type = &_savegame_type,
		.shared = &GetRustSharedServices(),
		.signs = &GetRustSignServices(),
		.town_commands = &GetRustTownCommandServices(),
	};
	return services;
}
bool CheckAbi_oldloader() { return AbiServicesComplete(GetRustOldLoaderServices()); }

bool LoadOldSaveGame(std::string_view file)
{
	/* Open file */
	std::optional<FileHandle> f = FioFOpenFile(file, "rb", NO_DIRECTORY);

	StringID error = openttd_rust_oldloader_load(&GetRustOldLoaderServices(), f.has_value() ? static_cast<FILE *>(*f) : nullptr, file.data(), file.size());
	if (error == STR_NULL) return true;

	SetSaveLoadError(error);
	return false;
}

std::string GetOldSaveGameName(std::string_view file)
{
	auto f = FioFOpenFile(file, "rb", NO_DIRECTORY);
	if (!f.has_value()) return {};

	std::string name;
	openttd_rust_oldloader_save_game_name(*f, [](void *target, const uint8_t *bytes, size_t length) noexcept {
		static_cast<std::string *>(target)->assign(reinterpret_cast<const char *>(bytes), length);
	}, &name);
	return name;
}
