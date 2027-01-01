/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_gui.h Functions related to the vehicle's GUIs. */

#ifndef VEHICLE_GUI_H
#define VEHICLE_GUI_H

#include "window_type.h"
#include "vehicle_type.h"
#include "cargo_type.h"
#include "timer/timer_game_calendar.h"
#include "economy_type.h"
#include "sortlist_type.h"
#include "vehicle_base.h"
#include "window_gui.h"
#include "dropdown_type.h"
#include "vehiclelist.h"
#include "order_type.h"
#include "station_type.h"
#include "engine_type.h"
#include "company_type.h"
#include "rust/vehicle_gui_ffi.h"
#include "rust/vehicle_services.h"

inline void ShowVehicleRefitWindow(const Vehicle *v, VehicleOrderID order, Window *parent, bool auto_refit = false) { openttd_rust_show_vehicle_refit_window(RustVehicle(v), order, parent, auto_refit); }
inline void ShowTimetableWindow(const Vehicle *v) { openttd_rust_show_timetable_window(RustVehicle(v)); }
inline void DrawOrderString(const Vehicle *v, VehicleOrderID order_index, int y, bool selected, int left, int middle, int right) { openttd_rust_draw_order_string(RustVehicle(v), order_index, y, selected, left, middle, right); }

/** Special values for vehicle-related windows for the data parameter of #InvalidateWindowData. */
enum VehicleInvalidateWindowData : int {
	VIWD_REMOVE_ALL_ORDERS = -1, ///< Removed / replaced all orders (after deleting / sharing).
	VIWD_MODIFY_ORDERS     = -2, ///< Other order modifications.
	VIWD_CONSIST_CHANGED   = -3, ///< Vehicle composition was changed.
	VIWD_AUTOREPLACE       = -4, ///< Autoreplace replaced the vehicle.
};

#include "abi-record-vehicle_gui.h"

/**
 * Draws an image of a vehicle chain
 * @param v         Front vehicle
 * @param r         Rect to draw at
 * @param selection Selected vehicle to draw a frame around
 * @param skip      Number of pixels to skip at the front (for scrolling)
 */
inline void DrawVehicleImage(const Vehicle *v, const Rect &r, VehicleID selection, EngineImageType image_type, int skip)
{
	openttd_rust_draw_vehicle_image(RustVehicle(v), &r, selection.base(), image_type, skip, VehicleID::Invalid().base());
}

inline void ShowVehicleListWindow(const Vehicle *v) { openttd_rust_show_vehicle_list_window_shared_orders(RustVehicle(v)); }

inline VehicleCellSize GetVehicleImageCellSize(VehicleType type, EngineImageType image_type)
{
	VehicleCellSize out{};
	openttd_rust_get_vehicle_image_cell_size(type, image_type, &out);
	return out;
}

#endif /* VEHICLE_GUI_H */
