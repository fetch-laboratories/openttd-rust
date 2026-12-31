/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file rail_gui.h Functions/types etc. related to the rail GUI. */

#ifndef RAIL_GUI_H
#define RAIL_GUI_H

#include "rail_type.h"
#include "dropdown_type.h"

extern "C" void OPENTTD_RUST_CALL openttd_rust_reset_signal_variant();
/** Updates the current signal variant used in the signal GUI to the one adequate to current year (openttd-gui, rail_gui.rs). */
inline void ResetSignalVariant() { openttd_rust_reset_signal_variant(); }

extern "C" void OPENTTD_RUST_CALL openttd_rust_show_rail_type_drop_down_list(OpenTTDWindow *w, bool for_replacement, int32_t selected, int32_t button, uint32_t width, uint8_t options);
/**
 * Show a drop down list for all the rail types of the local company (openttd-gui, rail_gui.rs).
 * @param for_replacement Whether this list is for the replacement window, which has an 'all types' item too.
 */
inline void ShowRailTypeDropDownList(Window *w, bool for_replacement, int selected, WidgetID button, uint width = 0, DropDownOptions options = {}) { openttd_rust_show_rail_type_drop_down_list(w, for_replacement, selected, button, width, options.base()); }

/** Settings for which signals are shown by the signal GUI. */
enum SignalGUISettings : uint8_t {
	SIGNAL_GUI_PATH = 0, ///< Show path signals only.
	SIGNAL_GUI_ALL = 1,  ///< Show all signals, including block and presignals.
};

/** Settings for which signals are cycled through by control-clicking on the signal with the signal tool. */
enum SignalCycleSettings : uint8_t {
	SIGNAL_CYCLE_GROUP = 0, ///< Cycle through current signal group (block or path) only.
	SIGNAL_CYCLE_ALL = 1,   ///< Cycle through all signals visible to the player.
};

#endif /* RAIL_GUI_H */
