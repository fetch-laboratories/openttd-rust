/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file tilehighlight_func.h Functions related to tile highlights. */

#ifndef TILEHIGHLIGHT_FUNC_H
#define TILEHIGHLIGHT_FUNC_H

#include "gfx_type.h"
#include "tilehighlight_type.h"
#include "window_func.h"
#include "rust/viewport_ffi.h"

bool GUIPlaceProcDragXY(ViewportDragDropSelectionProcess proc, TileIndex start_tile, TileIndex end_tile);

inline void SetObjectToPlace(CursorID icon, PaletteID pal, HighLightStyle mode, WindowClass window_class, WindowNumber window_num) { openttd_rust_set_object_to_place(icon, pal, mode, window_class, window_num); }
inline void ResetObjectToPlace() { openttd_rust_reset_object_to_place(); }

inline void VpSelectTilesWithMethod(int x, int y, ViewportPlaceMethod method) { openttd_rust_vp_select_tiles_with_method(x, y, method); }
inline void VpStartDragging(ViewportDragDropSelectionProcess process) { openttd_rust_vp_start_dragging(process); }
inline void VpStartPlaceSizing(TileIndex tile, ViewportPlaceMethod method, ViewportDragDropSelectionProcess process) { openttd_rust_vp_start_place_sizing(tile.base(), method, process); }
/** Start a drag for demolishing an area, one corner of which is `tile` (viewport/placing.rs). */
inline void PlaceProc_DemolishArea(TileIndex tile) { VpStartPlaceSizing(tile, VPM_X_AND_Y, DDSP_DEMOLISH_AREA); }
inline void VpSetPresizeRange(TileIndex from, TileIndex to) { openttd_rust_vp_set_presize_range(from.base(), to.base()); }
inline void VpSetPlaceSizingLimit(int limit) { openttd_rust_vp_set_place_sizing_limit(limit); }

inline void UpdateTileSelection() { openttd_rust_update_tile_selection(); }

extern "C" TileHighlightData _thd;

/**
 * Get the window that started the current highlighting.
 * @return The window that requested the current tile highlighting, or \c nullptr if not available.
 */
inline Window *TileHighlightData::GetCallbackWnd() { return FindWindowById(this->window_class, this->window_number); }

#endif /* TILEHIGHLIGHT_FUNC_H */
