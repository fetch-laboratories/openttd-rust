/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file gamelog.h Functions to be called to log fundamental changes to the game */

#ifndef GAMELOG_H
#define GAMELOG_H

#include "newgrf_config.h"

/** The actions we log. */
enum GamelogActionType : uint8_t {
	GLAT_START,        ///< Game created
	GLAT_LOAD,         ///< Game loaded
	GLAT_GRF,          ///< GRF changed
	GLAT_CHEAT,        ///< Cheat was used
	GLAT_SETTING,      ///< Setting changed
	GLAT_GRFBUG,       ///< GRF bug was triggered
	GLAT_EMERGENCY,    ///< Emergency savegame
	GLAT_END,          ///< So we know how many GLATs are there
	GLAT_NONE  = 0xFF, ///< No logging active; in savegames, end of list
};

#include "rust/gamelog_ffi.h"
#include "rust/services_ffi.h"

/** The gamelog. Rust holds the log and its state (gamelog.rs); each method makes one call. */
class Gamelog {
public:
	void StartAction(GamelogActionType at) const { openttd_rust_gamelog_start_action(at); }
	void StopAction() const { openttd_rust_gamelog_stop_action(); }
	void StopAnyAction() const { openttd_rust_gamelog_stop_any_action(); }

	void Reset() const { openttd_rust_gamelog_reset(); }
	/** Start the log of a new game: its revision, mode and NewGRFs. */
	void StartNewGame() const { openttd_rust_gamelog_start_new_game(&GetRustSharedServices()); }

	void PrintConsole() const { openttd_rust_gamelog_print_console(); }

	void Emergency() const { openttd_rust_gamelog_emergency(&GetRustSharedServices()); }
	bool TestEmergency() const { return openttd_rust_gamelog_test_emergency() != 0; }

	void Setting(const std::string &name, int32_t oldval, int32_t newval) const { openttd_rust_gamelog_setting(&GetRustSharedServices(), {reinterpret_cast<const uint8_t *>(name.data()), name.size()}, oldval, newval); }

	void GRFUpdate(const GRFConfigList &oldc, const GRFConfigList &newc) const { openttd_rust_gamelog_grf_update(&GetRustSharedServices(), &oldc, &newc); }

	void Info(uint32_t *last_ottd_rev, uint8_t *ever_modified, bool *removed_newgrfs) const { openttd_rust_gamelog_info(last_ottd_rev, ever_modified, removed_newgrfs); }
	const GRFIdentifier &GetOverriddenIdentifier(const GRFConfig &c) const { return *openttd_rust_gamelog_get_overridden_identifier(&c); }
};

inline constexpr Gamelog _gamelog{}; ///< Gamelog instance

#endif /* GAMELOG_H */
