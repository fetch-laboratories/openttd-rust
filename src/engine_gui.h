/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_gui.h %Engine GUI functions, used by news_gui */

#ifndef ENGINE_GUI_H
#define ENGINE_GUI_H

#include "engine_type.h"
#include "gfx_type.h"
#include "strings_type.h"
#include "vehicle_type.h"
#include "rust/engine_gui_ffi.h"
#include "rust/newgrf_vehicle_ffi.h"

inline StringID GetEngineCategoryName(EngineID engine) { return openttd_rust_get_engine_category_name(engine.base()); }

/** Get a multi-line string with some technical data, describing the engine. */
inline std::string GetEngineInfoString(EngineID engine)
{
	std::string result;
	openttd_rust_get_engine_info_string(engine.base(), RustStringAppend, &result);
	return result;
}

/**
 * Draw an engine.
 * @param left   Minimum horizontal position to use for drawing the engine
 * @param right  Maximum horizontal position to use for drawing the engine
 * @param preferred_x Horizontal position to use for drawing the engine.
 * @param y      Vertical position to use for drawing the engine.
 * @param engine Engine to draw.
 * @param pal    Palette to use for drawing.
 */
inline void DrawVehicleEngine(int left, int right, int preferred_x, int y, EngineID engine, PaletteID pal, EngineImageType image_type) { openttd_rust_draw_vehicle_engine(left, right, preferred_x, y, engine.base(), pal, image_type); }

#endif /* ENGINE_GUI_H */
