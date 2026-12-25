/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file settings_type.h Types related to global configuration settings. */

#ifndef SETTINGS_TYPE_H
#define SETTINGS_TYPE_H

#include "command_type.h"
#include "timer/timer_game_calendar.h"
#include "economy_type.h"
#include "town_type.h"
#include "transport_type.h"
#include "network/network_type.h"
#include "company_type.h"
#include "cargotype.h"
#include "linkgraph/linkgraph_type.h"
#include "zoom_type.h"
#include "openttd.h"
#include "rail_gui.h"
#include "signal_type.h"
#include "timetable.h"
#include "rust/rust_vector.h"

/* Used to validate sizes of "max" value in settings. */
const size_t MAX_SLE_UINT8 = UINT8_MAX;
const size_t MAX_SLE_UINT16 = UINT16_MAX;
const size_t MAX_SLE_UINT32 = UINT32_MAX;
const size_t MAX_SLE_UINT = UINT_MAX;
const size_t MAX_SLE_INT8 = INT8_MAX;
const size_t MAX_SLE_INT16 = INT16_MAX;
const size_t MAX_SLE_INT32 = INT32_MAX;
const size_t MAX_SLE_INT = INT_MAX;

/** Settings profiles and highscore tables. */
enum SettingsProfile : uint8_t {
	SP_BEGIN = 0,
	SP_EASY = SP_BEGIN,                       ///< Easy difficulty.
	SP_MEDIUM,                                ///< Medium difficulty.
	SP_HARD,                                  ///< Hard difficulty.

	SP_END,                                   ///< End of setting profiles.

	SP_CUSTOM = SP_END,                       ///< No profile, special "custom" highscore.
	SP_SAVED_HIGHSCORE_END,                   ///< End of saved highscore tables.

	SP_MULTIPLAYER = SP_SAVED_HIGHSCORE_END,  ///< Special "multiplayer" highscore. Not saved, always specific to the current game.
	SP_HIGHSCORE_END,                         ///< End of highscore tables.
};

/** Available industry map generation densities. */
enum IndustryDensity : uint8_t {
	ID_FUND_ONLY, ///< The game does not build industries.
	ID_MINIMAL,   ///< Start with just the industries that must be present.
	ID_VERY_LOW,  ///< Very few industries at game start.
	ID_LOW,       ///< Few industries at game start.
	ID_NORMAL,    ///< Normal amount of industries at game start.
	ID_HIGH,      ///< Many industries at game start.

	ID_CUSTOM,    ///< Custom number of industries.

	ID_END,       ///< Number of industry density settings.
};

/** Possible options for the Borders pulldown in the Genworld GUI. */
enum BorderFlagPresets : uint8_t {
	BFP_RANDOM = 0,
	BFP_MANUAL,
	BFP_INFINITE_WATER,
};

/** Possible values for the "timekeeping_units" setting. */
enum TimekeepingUnits : uint8_t {
	TKU_CALENDAR = 0,
	TKU_WALLCLOCK,
};

/** Possible values for "use_relay_service" setting. */
enum UseRelayService : uint8_t {
	URS_NEVER = 0,
	URS_ASK,
	URS_ALLOW,
};

/** Possible values for "participate_survey" setting. */
enum ParticipateSurvey : uint8_t {
	PS_ASK = 0,
	PS_NO,
	PS_YES,
};

/** Right-click to close window actions. */
enum RightClickClose : uint8_t {
	RCC_NO = 0,
	RCC_YES,
	RCC_YES_EXCEPT_STICKY,
};

/** Possible values for "place_houses" setting. */
enum PlaceHouses : uint8_t {
	PH_FORBIDDEN = 0,
	PH_ALLOWED,
	PH_ALLOWED_CONSTRUCTED,
};

/* The settings' records, which Rust defines (settings_type.rs). */
#include "abi-record-linkgraph_settings.h"
#include "abi-record-settings.h"
using LinkGraphSettings = OpenTTDLinkGraphJobSettings;

/** The distribution type that \a settings give a cargo. */
inline DistributionType GetDistributionType(const LinkGraphSettings &settings, CargoType cargo)
{
	if (IsCargoInClass(cargo, CargoClass::Passengers)) return static_cast<DistributionType>(settings.distribution_pax);
	if (IsCargoInClass(cargo, CargoClass::Mail)) return static_cast<DistributionType>(settings.distribution_mail);
	if (IsCargoInClass(cargo, CargoClass::Armoured)) return static_cast<DistributionType>(settings.distribution_armoured);
	return static_cast<DistributionType>(settings.distribution_default);
}

/** Settings relating to viewport/smallmap scrolling. */
enum ViewportScrollMode : uint8_t {
	VSM_VIEWPORT_RMB_FIXED, ///< Viewport moves with mouse movement on holding right mouse button, cursor position is fixed.
	VSM_MAP_RMB_FIXED,      ///< Map moves with mouse movement on holding right mouse button, cursor position is fixed.
	VSM_MAP_RMB,            ///< Map moves with mouse movement on holding right mouse button, cursor moves.
	VSM_MAP_LMB,            ///< Map moves with mouse movement on holding left mouse button, cursor moves.
	VSM_END,                ///< Number of scroll mode settings.
};

/** Settings related to scroll wheel behavior. */
enum ScrollWheelScrollingSetting : uint8_t {
	SWS_ZOOM_MAP = 0,       ///< Scroll wheel zooms the map.
	SWS_SCROLL_MAP = 1,     ///< Scroll wheel scrolls the map.
	SWS_OFF = 2             ///< Scroll wheel has no effect.
};

/**
 * Returns true when the user has sufficient privileges to edit newgrfs on a running game
 * @return whether the user has sufficient privileges to edit newgrfs in an existing game
 */
inline bool UserIsAllowedToChangeNewGRFs(const GUISettings &gui)
{
	return gui.scenario_developer || gui.newgrf_developer_tools;
}

/* Rust's storage, which both languages read and write in place. */
extern "C" {
/** The current settings for this game. */
extern ClientSettings _settings_client;

/** The current settings for this game. */
extern GameSettings _settings_game;

/** The settings values that are used for new games and/or modified in config file. */
extern GameSettings _settings_newgame;

extern uint8_t _old_diff_level; ///< Old difficulty level from old savegames.
extern uint8_t _old_units; ///< Old units from old savegames.

/** Free the strings of a local GameSettings that a load filled. */
void openttd_rust_game_settings_free_strings(const GameSettings *);

/** Old vehicle settings, which were game settings before, and are company settings now. (Needed for savegame conversion) */
extern VehicleDefaultSettings _old_vds;
}

/**
 * Get the settings-object applicable for the current situation: the newgame settings
 * when we're in the main menu and otherwise the settings of the current game.
 */
inline GameSettings &GetGameSettings()
{
	return (_game_mode == GM_MENU) ? _settings_newgame : _settings_game;
}

#endif /* SETTINGS_TYPE_H */
