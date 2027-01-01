/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file gui.h GUI functions that shouldn't be here. */

#ifndef GUI_H
#define GUI_H

#include "strings_type.h"
#include "vehicle_type.h"
#include "economy_type.h"
#include "tile_type.h"
#include "transport_type.h"
#include "story_type.h"
#include "company_type.h"
#include "industry_type.h"
#include "rust/viewport_ffi.h"

struct Window;

/* main_gui.cpp */

/* train_gui.cpp */
void ShowOrdersWindow(const Vehicle *v);

/* genworld_gui.rs */
extern "C" void openttd_rust_show_heightmap_load();
inline void ShowHeightmapLoad() { openttd_rust_show_heightmap_load(); }

/* town_gui.cpp */
void ShowTownDirectory();
void ShowFoundTownWindow();

/* industry_gui.cpp */
void ShowIndustryCargoesWindow(IndustryType id);

/* subsidy_gui.cpp */
void ShowSubsidiesList();

/* viewport_gui.rs */

/**
 * Show a new Extra Viewport window.
 * @param tile Tile to center the view on. INVALID_TILE means to use the center of main viewport.
 */
inline void ShowExtraViewportWindow(TileIndex tile = INVALID_TILE) { openttd_rust_show_extra_viewport_window(tile.base()); }

/* music_gui.cpp */
void ShowMusicWindow();

#endif /* GUI_H */
