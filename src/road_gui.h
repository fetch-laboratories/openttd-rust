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

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_connect_road_to_structure(uint32_t tile, DiagDirection direction);
void OPENTTD_RUST_CALL openttd_rust_show_road_type_drop_down_list(OpenTTDWindow *w, uint8_t rtts, bool for_replacement, int32_t selected, int32_t button, uint32_t width, uint8_t options);
}
/**
 * If required, connects a new structure to an existing road or tram by building the missing roadbit (openttd-kernels, road_gui.rs).
 * @param tile Tile containing the structure to connect.
 * @param direction Direction to check.
 */
inline void ConnectRoadToStructure(TileIndex tile, DiagDirection direction) { openttd_rust_connect_road_to_structure(tile.base(), direction); }
/**
 * Show a drop down list for the road types of the local company (openttd-gui, road_gui.rs).
 * @param for_replacement Whether this list is for the replacement window, which has an 'all types' item too.
 */
inline void ShowRoadTypeDropDownList(Window *w, RoadTramTypes rtts, bool for_replacement, int selected, WidgetID button, uint width = 0, DropDownOptions options = {}) { openttd_rust_show_road_type_drop_down_list(w, rtts, for_replacement, selected, button, width, options.base()); }

#endif /* ROAD_GUI_H */
