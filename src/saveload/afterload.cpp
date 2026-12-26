/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file afterload.cpp Code updating data after game load */

#include "../stdafx.h"
#include "../viewport_func.h"
#include "../gamelog.h"
#include "../news_func.h"
#include "../newgrf.h"
#include "../newgrf_config.h"
#include "../picker_func.h"
#include "../script/script_gui.h"
#include "../settings_type.h"
#include "../signs_func.h"
#include "../station_func.h"
#include "../string_func.h"
#include "../texteff.hpp"
#include "../town.h"
#include "../vehicle_func.h"
#include "../error_func.h"

#include "saveload_internal.h"

#include "table/strings.h"

#include "../rust/afterload_ffi.h"
#include "../rust/afterload_table.h"
#include "../rust/industry_ffi.h"
#include "../rust/misc_sl_table.h"
#include "../rust/owned_bytes.h"
#include "../rust/road_command_services.h"
#include "../rust/script_core_ffi.h"
#include "../rust/service_table_check.hpp"
#include "../rust/session_ffi.h"
#include "../rust/tile_owner_services.h"
#include "../rust/vehicle_services.h"
#include "abi-visit-OpenTTDAfterLoadServices.hpp"

#include "../safeguards.h"


void ClearAllCachedNames()
{
	ClearAllStationCachedNames();
	ClearAllTownCachedNames();
	openttd_rust_industry_clear_cached_names();
}

const OpenTTDAfterLoadServices &GetRustAfterLoadServices() noexcept
{
	static const OpenTTDAfterLoadServices services{
		.delete_invalid_engine_news = []() noexcept { DeleteInvalidEngineNews(); },
		.invalidate_all_picker_windows = []() noexcept { InvalidateAllPickerWindows(); },
		.reset_vehicle_viewport_hash = []() noexcept { ResetVehicleViewportHash(); },
		.reset_viewport = []() noexcept { ResetViewportAfterLoadGame(); },
		.road = &GetRustRoadCommandServices(),
		.savegame_type = &_savegame_type,
		.session = &GetRustSessionServices(),
		.show_script_debug_window_if_script_error = []() noexcept { ShowScriptDebugWindowIfScriptError(); },
		.vehicles = &GetRustVehicleServices(),
	};
	return services;
}
bool CheckAbi_afterload() { return AbiServicesComplete(GetRustAfterLoadServices()); }

/**
 * Perform a (large) amount of savegame conversion *magic* in order to
 * load older savegames and to fill the caches for various purposes.
 * @return True iff conversion went without a problem.
 */
bool AfterLoadGame()
{
	openttd_rust_set_signal_handlers();

	RustTileOwnerContext ownership;
	OpenTTDRoadCommandSlot road;
	OpenTTDAfterLoadResult result;
	RustScriptFrame([&](ScriptUnwind *unwind) { result = openttd_rust_after_load_game(&GetRustAfterLoadServices(), &ownership.view, &road, unwind); });

	switch (result.status) {
		case OPENTTD_RUST_AFTER_LOAD_DONE: return true;
		case OPENTTD_RUST_AFTER_LOAD_RETURN_FALSE:
			if (result.string != STR_NULL) SetSaveLoadError(result.string);
			/* Restore the signals */
			openttd_rust_reset_signal_handlers();
			return false;
		/* SlError enters Rust again, so it is raised here; it leaves the signal handlers installed. */
		case OPENTTD_RUST_AFTER_LOAD_CORRUPT: SlErrorCorrupt(result.message);
		case OPENTTD_RUST_AFTER_LOAD_ERROR: SlError(result.string);
		default: NOT_REACHED(); // RustScriptFrame rethrew what a script raised.
	}
}

/**
 * Reload all NewGRF files during a running game. This is a cut-down
 * version of AfterLoadGame().
 */
void ReloadNewGRFData()
{
	const char *message = openttd_rust_reload_newgrf_data(&GetRustAfterLoadServices());
	if (message != nullptr) SlErrorCorrupt(message);
}
