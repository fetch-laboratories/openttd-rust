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
#include "../linkgraph/linkgraphschedule.h"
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

#include "saveload.h"

#include "table/strings.h"

#include "../rust/afterload_ffi.h"
#include "../rust/afterload_table.h"
#include "../rust/clock_ffi.h"
#include "../rust/engine_ffi.h"
#include "../rust/industry_ffi.h"
#include "../rust/owned_bytes.h"
#include "../rust/road_command_services.h"
#include "../rust/script_core_ffi.h"
#include "../rust/service_table_check.hpp"
#include "../rust/saveload_ffi.h"
#include "../rust/session_ffi.h"
#include "../rust/signs_ffi.h"
#include "../rust/town_command_ffi.h"
#include "../rust/string_sink_ffi.h"
#include "../rust/tile_owner_services.h"
#include "../rust/vehicle_services.h"
#include "abi-table-oldloader.h"
#include "abi-table-saveload.h"
#include "abi-visit-OpenTTDAfterLoadServices.hpp"
#include "abi-visit-OpenTTDOldLoaderServices.hpp"
#include "abi-visit-OpenTTDSaveLoadServices.hpp"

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
		.road = &GetRustRoadCommandServices(),
		.session = &GetRustSessionServices(),
		.show_script_debug_window_if_script_error = []() noexcept { ShowScriptDebugWindowIfScriptError(); },
		.vehicles = &GetRustVehicleServices(),
	};
	return services;
}

static const OpenTTDOldLoaderServices &GetRustOldLoaderServices() noexcept
{
	static const OpenTTDOldLoaderServices services{
		.clock = &GetRustClockServices(),
		.engines = &EngineServices(),
		.shared = &GetRustSharedServices(),
		.signs = &GetRustSignServices(),
		.town_commands = &GetRustTownCommandServices(),
	};
	return services;
}

/** Exception of a script's Save under the Rust codec, which drops it. */
static std::exception_ptr _sl_native_exception;

static const OpenTTDSaveLoadServices &GetRustSaveLoadServices() noexcept
{
	static const OpenTTDSaveLoadServices services{
		.after_load = &GetRustAfterLoadServices(),
		.clear_exception = [](ScriptUnwind *slot) noexcept { *reinterpret_cast<std::exception_ptr *>(slot) = nullptr; },
		.native_exception = reinterpret_cast<ScriptUnwind *>(&_sl_native_exception),
		.old_loader = &GetRustOldLoaderServices(),
		.orders = &GetRustOrdersLeaves(),
		.schedule = &LinkGraphSchedule::services,
		.shared = &GetRustSharedServices(),
	};
	return services;
}
/* Bound before main, because -q previews a savegame while the options are read. */
[[maybe_unused]] static const bool _rust_saveload_bound = (openttd_rust_saveload_bind(&GetRustSaveLoadServices()), true);

bool CheckAbi_afterload()
{
	return AbiServicesComplete(GetRustAfterLoadServices()) && AbiServicesComplete(GetRustOldLoaderServices()) && AbiServicesComplete(GetRustSaveLoadServices());
}

/**
 * Error handler for corrupt savegames. Sets everything up to show the
 * error message and to clean up the mess of a partial savegame load.
 * @param msg Location the corruption has been spotted.
 * @note This function does never return as it throws an exception to
 *       break out of all the saveload code.
 */
[[noreturn]] void SlErrorCorrupt(const std::string &msg)
{
	openttd_rust_saveload_error_corrupt({reinterpret_cast<const uint8_t *>(msg.data()), msg.size()});
	throw std::exception();
}

/** ScriptInstance::SaveEmpty: store a value as an empty savegame. */
void SlScriptSaveEmpty()
{
	openttd_rust_script_instance_save_empty(&GetRustSaveLoadServices());
}

/**
 * Save one byte of a script's data.
 * @param script_sl_byte The byte.
 */
void SlScriptByte(uint8_t script_sl_byte)
{
	openttd_rust_script_instance_save_byte(&GetRustSaveLoadServices(), script_sl_byte);
}

/**
 * Save the value of an integer in a script's data.
 * @param value The integer.
 */
void SlScriptInteger(int64_t value)
{
	openttd_rust_script_instance_save_integer(&GetRustSaveLoadServices(), value);
}

/**
 * Save the length and the text of a string in a script's data, with its terminating zero.
 * @param view The string, of at most 253 bytes.
 */
void SlScriptString(std::string_view view)
{
	openttd_rust_script_instance_save_string(&GetRustSaveLoadServices(), reinterpret_cast<const uint8_t *>(view.data()), view.size());
}

/**
 * Get the default name for a savegame *or* screenshot.
 */
std::string GenerateDefaultSaveName()
{
	std::string name;
	openttd_rust_generate_default_save_name(RustStringAppend, &name);
	return name;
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
