/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file toolbar_gui.h Stuff related to the (main) toolbar. */

#ifndef TOOLBAR_GUI_H
#define TOOLBAR_GUI_H

#include "rail_type.h"
#include "road_type.h"
#include "rust/call_ffi.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_allocate_toolbar();
void OPENTTD_RUST_CALL openttd_rust_toggle_bounding_boxes();
void OPENTTD_RUST_CALL openttd_rust_toggle_dirty_blocks();
void OPENTTD_RUST_CALL openttd_rust_toggle_widget_outlines();

extern RailType _last_built_railtype;
extern RoadType _last_built_roadtype;
extern RoadType _last_built_tramtype;
extern uint _toolbar_width;
}

/* toolbar_gui.rs */
inline void AllocateToolbar() { openttd_rust_allocate_toolbar(); }
inline void ToggleBoundingBoxes() { openttd_rust_toggle_bounding_boxes(); }
inline void ToggleDirtyBlocks() { openttd_rust_toggle_dirty_blocks(); }
inline void ToggleWidgetOutlines() { openttd_rust_toggle_widget_outlines(); }

#endif /* TOOLBAR_GUI_H */
