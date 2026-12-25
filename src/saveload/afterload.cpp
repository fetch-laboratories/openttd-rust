/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file afterload.cpp Code updating data after game load */

#include "../stdafx.h"
#include "../viewport_func.h"
#include "../viewport_kdtree.h"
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

#include <signal.h>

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

extern const OpenTTDDateAddresses _sl_date_addresses;
extern uint8_t _old_units;
extern VehicleDefaultSettings _old_vds;

/**
 * Update the viewport coordinates of all signs.
 */
void UpdateAllVirtCoords()
{
	UpdateAllStationVirtCoords();
	UpdateAllSignVirtCoords();
	UpdateAllTownVirtCoords();
	UpdateAllTextEffectVirtCoords();
	RebuildViewportKdtree();
}

void ClearAllCachedNames()
{
	ClearAllStationCachedNames();
	ClearAllTownCachedNames();
	openttd_rust_industry_clear_cached_names();
}

typedef void (CDECL *SignalHandlerPointer)(int);
static SignalHandlerPointer _prev_segfault = nullptr;
static SignalHandlerPointer _prev_abort    = nullptr;
static SignalHandlerPointer _prev_fpe      = nullptr;

static void CDECL HandleSavegameLoadCrash(int signum);

/**
 * Replaces signal handlers of SIGSEGV and SIGABRT
 * and stores pointers to original handlers in memory.
 */
static void SetSignalHandlers()
{
	_prev_segfault = signal(SIGSEGV, HandleSavegameLoadCrash);
	_prev_abort    = signal(SIGABRT, HandleSavegameLoadCrash);
	_prev_fpe      = signal(SIGFPE,  HandleSavegameLoadCrash);
}

/**
 * Resets signal handlers back to original handlers.
 */
static void ResetSignalHandlers()
{
	signal(SIGSEGV, _prev_segfault);
	signal(SIGABRT, _prev_abort);
	signal(SIGFPE,  _prev_fpe);
}

/** Was the saveload crash because of missing NewGRFs? */
static bool _saveload_crash_with_missing_newgrfs = false;

/**
 * Did loading the savegame cause a crash? If so,
 * were NewGRFs missing?
 * @return when the saveload crashed due to missing NewGRFs.
 */
bool SaveloadCrashWithMissingNewGRFs()
{
	return _saveload_crash_with_missing_newgrfs;
}

/**
 * Signal handler used to give a user a more useful report for crashes during
 * the savegame loading process; especially when there's problems with the
 * NewGRFs that are required by the savegame.
 * @param signum received signal
 */
static void CDECL HandleSavegameLoadCrash(int signum)
{
	ResetSignalHandlers();

	std::string message;
	message.reserve(1024);
	message += "Loading your savegame caused OpenTTD to crash.\n";

	_saveload_crash_with_missing_newgrfs = std::ranges::any_of(_grfconfig, [](const auto &c) { return c->flags.Test(GRFConfigFlag::Compatible) || c->status == GCS_NOT_FOUND; });

	if (_saveload_crash_with_missing_newgrfs) {
		message +=
			"This is most likely caused by a missing NewGRF or a NewGRF that\n"
			"has been loaded as replacement for a missing NewGRF. OpenTTD\n"
			"cannot easily determine whether a replacement NewGRF is of a newer\n"
			"or older version.\n"
			"It will load a NewGRF with the same GRF ID as the missing NewGRF.\n"
			"This means that if the author makes incompatible NewGRFs with the\n"
			"same GRF ID, OpenTTD cannot magically do the right thing. In most\n"
			"cases, OpenTTD will load the savegame and not crash, but this is an\n"
			"exception.\n"
			"Please load the savegame with the appropriate NewGRFs installed.\n"
			"The missing/compatible NewGRFs are:\n";

		for (const auto &c : _grfconfig) {
			if (c->flags.Test(GRFConfigFlag::Compatible)) {
				const GRFIdentifier &replaced = _gamelog.GetOverriddenIdentifier(*c);
				format_append(message, "NewGRF {:08X} (checksum {}) not found.\n  Loaded NewGRF \"{}\" (checksum {}) with same GRF ID instead.\n",
						std::byteswap(c->ident.grfid), FormatArrayAsHex(c->original_md5sum), RustBytesView(c->filename), FormatArrayAsHex(replaced.md5sum));
			}
			if (c->status == GCS_NOT_FOUND) {
				format_append(message, "NewGRF {:08X} ({}) not found; checksum {}.\n",
						std::byteswap(c->ident.grfid), RustBytesView(c->filename), FormatArrayAsHex(c->ident.md5sum));
			}
		}
	} else {
		message +=
			"This is probably caused by a corruption in the savegame.\n"
			"Please file a bug report and attach this savegame.\n";
	}

	ShowInfoI(message);

	SignalHandlerPointer call = nullptr;
	switch (signum) {
		case SIGSEGV: call = _prev_segfault; break;
		case SIGABRT: call = _prev_abort; break;
		case SIGFPE:  call = _prev_fpe; break;
		default: NOT_REACHED();
	}
	if (call != nullptr) call(signum);
}

const OpenTTDAfterLoadServices &GetRustAfterLoadServices() noexcept
{
	static const OpenTTDAfterLoadServices services{
		.client_company_settings = &_settings_client.company,
		.date_addresses = &_sl_date_addresses,
		.delete_invalid_engine_news = []() noexcept { DeleteInvalidEngineNews(); },
		.gamelog_grf_add_list = []() noexcept { _gamelog.GRFAddList(_grfconfig); },
		.gamelog_grf_compatible = [](const GRFIdentifier *newg) noexcept { _gamelog.GRFCompatible(*newg); },
		.gamelog_grf_remove = [](uint32_t grfid) noexcept { _gamelog.GRFRemove(grfid); },
		.gamelog_oldver = []() noexcept { _gamelog.Oldver(); },
		.gamelog_print_debug = [](int32_t level) noexcept { _gamelog.PrintDebug(level); },
		.gamelog_test_mode = []() noexcept { _gamelog.TestMode(); },
		.gamelog_test_revision = []() noexcept { _gamelog.TestRevision(); },
		.invalidate_all_picker_windows = []() noexcept { InvalidateAllPickerWindows(); },
		.newgame_competitors_interval = &_settings_newgame.difficulty.competitors_interval,
		.old_units = &_old_units,
		.old_vds = &_old_vds,
		.rebuild_viewport_kdtree = []() noexcept { RebuildViewportKdtree(); },
		.reset_signal_handlers = []() noexcept { ResetSignalHandlers(); },
		.reset_vehicle_viewport_hash = []() noexcept { ResetVehicleViewportHash(); },
		.reset_viewport = []() noexcept { ResetViewportAfterLoadGame(); },
		.road = &GetRustRoadCommandServices(),
		.savegame_type = &_savegame_type,
		.session = &GetRustSessionServices(),
		.show_script_debug_window_if_script_error = []() noexcept { ShowScriptDebugWindowIfScriptError(); },
		.update_all_virt_coords = []() noexcept { UpdateAllVirtCoords(); },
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
	SetSignalHandlers();

	RustTileOwnerContext ownership;
	OpenTTDRoadCommandSlot road;
	OpenTTDAfterLoadResult result;
	RustScriptFrame([&](ScriptUnwind *unwind) { result = openttd_rust_after_load_game(&GetRustAfterLoadServices(), &ownership.view, &road, unwind); });

	switch (result.status) {
		case OPENTTD_RUST_AFTER_LOAD_DONE: return true;
		case OPENTTD_RUST_AFTER_LOAD_RETURN_FALSE:
			if (result.string != STR_NULL) SetSaveLoadError(result.string);
			/* Restore the signals */
			ResetSignalHandlers();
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
