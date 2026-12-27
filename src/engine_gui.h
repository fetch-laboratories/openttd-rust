/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_gui.h %Engine GUI functions, used by build_vehicle_gui and autoreplace_gui */

#ifndef ENGINE_GUI_H
#define ENGINE_GUI_H

#include "engine_type.h"
#include "rust/newgrf_vehicle_ffi.h"
#include "group_type.h"
#include "newgrf_badge_gui.h"
#include "sortlist_type.h"
#include "gfx_type.h"
#include "vehicle_type.h"
#include "engine_base.h"
#include "window_gui.h"
#include "rust/engine_gui_ffi.h"

#include "abi-record-engine_gui.h"

typedef GUIList<GUIEngineListItem, std::nullptr_t, CargoType> GUIEngineList;

/**
 * Sort all items using quick sort.
 * @param el list to be sorted
 * @param type the vehicle type
 * @param criterion the place of the order among those of the vehicle type
 * @param direction \c false = descending, \c true = ascending.
 */
inline void EngList_Sort(GUIEngineList &el, VehicleType type, uint8_t criterion, bool direction) { openttd_rust_eng_list_sort(el.data(), el.size(), type, criterion, direction, 0, el.size()); }

/**
 * Sort selected range of items (on indices @ <begin, begin+num_items-1>)
 * @param el list to be sorted
 * @param type the vehicle type
 * @param criterion the place of the order among those of the vehicle type
 * @param direction \c false = descending, \c true = ascending.
 * @param begin start of sorting
 * @param num_items count of items to be sorted
 */
inline void EngList_SortPartial(GUIEngineList &el, VehicleType type, uint8_t criterion, bool direction, size_t begin, size_t num_items) { openttd_rust_eng_list_sort(el.data(), el.size(), type, criterion, direction, begin, num_items); }

/** Sort a list of trains by engine / wagon, and forget the names that the order by name has cached. */
inline void SortTrainEnginesThenWagons(GUIEngineList &el) { openttd_rust_sort_train_engines_then_wagons(el.data(), el.size()); }

/** Get the string of the order with a place among those of the vehicle type. */
inline StringID GetEngineSortString(VehicleType type, uint8_t criterion) { return openttd_rust_engine_sort_string(type, criterion); }

inline StringID GetEngineCategoryName(EngineID engine) { return openttd_rust_get_engine_category_name(engine.base()); }

/** Get a multi-line string with some technical data, describing the engine. */
inline std::string GetEngineInfoString(EngineID engine)
{
	std::string result;
	openttd_rust_get_engine_info_string(engine.base(), RustStringAppend, &result);
	return result;
}

/**
 * Try to get the NewGRF engine additional text callback as an optional std::string.
 * @param engine The engine whose additional text to get.
 * @return The std::string if present, otherwise std::nullopt.
 */
inline std::optional<std::string> GetNewGRFAdditionalText(EngineID engine)
{
	std::string result;
	if (openttd_rust_get_newgrf_additional_text(engine.base(), RustStringAppend, &result) == 0) return std::nullopt;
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

/* Rust's statics (build_vehicle_gui.rs), read and written in place, with an element for each vehicle type. */
extern "C" uint8_t _engine_sort_last_criteria[VEH_COMPANY_END];    ///< Last set sort criteria.
extern "C" bool _engine_sort_last_order[VEH_COMPANY_END];          ///< Last set direction of the sort order.
extern "C" bool _engine_sort_show_hidden_engines[VEH_COMPANY_END]; ///< Last set 'show hidden engines' setting.

inline uint GetEngineListHeight(VehicleType type) { return openttd_rust_get_engine_list_height(type); }
inline void DisplayVehicleSortDropDown(Window *w, VehicleType vehicle_type, int selected, WidgetID button) { openttd_rust_display_vehicle_sort_drop_down(w, vehicle_type, selected, button); }

/** Engine drawing loop */
inline void DrawEngineList(VehicleType type, const Rect &r, const GUIEngineList &eng_list, const Scrollbar &sb, EngineID selected_id, bool show_count, GroupID selected_group, const GUIBadgeClasses &badge_classes)
{
	const auto widths = badge_classes.GetColumnWidths();
	const OpenTTDEngineList list{
		.eng_list = eng_list.data(),
		.eng_count = eng_list.size(),
		.sb = const_cast<NWidgetScrollbar *>(static_cast<const NWidgetScrollbar *>(&sb)),
		.badge_classes = &badge_classes,
		.badge_column_widths = widths.data(),
		.badge_column_count = widths.size(),
		.r = r,
		.selected_id = selected_id,
		.selected_group = selected_group,
		.type = type,
		.show_count = show_count,
	};
	openttd_rust_draw_engine_list(&list);
}

/**
 * Add children to GUI engine list to build a hierarchical tree.
 * @param dst Destination list, which is empty. It grows only if its storage has no room for the tree.
 * @param src Source list.
 */
inline void GUIEngineListAddChildren(GUIEngineList &dst, const GUIEngineList &src)
{
	dst.resize(dst.capacity());
	const size_t length = openttd_rust_gui_engine_list_add_children(dst.data(), dst.size(), src.data(), src.size());
	const bool fits = length <= dst.size();
	dst.resize(length);
	if (!fits) openttd_rust_gui_engine_list_add_children(dst.data(), length, src.data(), src.size());
}

#endif /* ENGINE_GUI_H */
