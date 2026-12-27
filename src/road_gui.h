/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road_gui.h Functions/types related to the road GUIs. */

#ifndef ROAD_GUI_H
#define ROAD_GUI_H

#include "road.h"
#include "road_type.h"
#include "tile_type.h"
#include "direction_type.h"
#include "dropdown_type.h"

struct Window *ShowBuildRoadToolbar(RoadType roadtype);
struct Window *ShowBuildRoadScenToolbar(RoadType roadtype);
void ConnectRoadToStructure(TileIndex tile, DiagDirection direction);
void InitializeRoadGUI();

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_show_road_type_drop_down_list(OpenTTDWindow *w, uint8_t rtts, bool for_replacement, int32_t selected, int32_t button, uint32_t width, uint8_t options);
void OPENTTD_RUST_CALL openttd_rust_show_scen_road_type_drop_down_list(OpenTTDWindow *w, uint8_t rtts, int32_t selected, int32_t button, uint32_t width, uint8_t options);
}
/**
 * Show a drop down list for the road types of the local company (openttd-gui, road_gui.rs).
 * @param for_replacement Whether this list is for the replacement window, which has an 'all types' item too.
 */
inline void ShowRoadTypeDropDownList(Window *w, RoadTramTypes rtts, bool for_replacement, int selected, WidgetID button, uint width = 0, DropDownOptions options = {}) { openttd_rust_show_road_type_drop_down_list(w, rtts, for_replacement, selected, button, width, options.base()); }
/** Show a drop down list for the road types of the scenario editor. */
inline void ShowScenRoadTypeDropDownList(Window *w, RoadTramTypes rtts, int selected, WidgetID button, uint width, DropDownOptions options) { openttd_rust_show_scen_road_type_drop_down_list(w, rtts, selected, button, width, options.base()); }

#endif /* ROAD_GUI_H */
