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
#include "rust/engine_gui_ffi.h"
#include "rust/vehicle_gui_ffi.h"
#include "rust/vehicle_services.h"

void ShowVehicleRefitWindow(const Vehicle *v, VehicleOrderID order, Window *parent, bool auto_refit = false);

/** Special values for vehicle-related windows for the data parameter of #InvalidateWindowData. */
enum VehicleInvalidateWindowData : int {
	VIWD_REMOVE_ALL_ORDERS = -1, ///< Removed / replaced all orders (after deleting / sharing).
	VIWD_MODIFY_ORDERS     = -2, ///< Other order modifications.
	VIWD_CONSIST_CHANGED   = -3, ///< Vehicle composition was changed.
	VIWD_AUTOREPLACE       = -4, ///< Autoreplace replaced the vehicle.
};

#include "abi-record-vehicle_gui.h"

/** Set the cargo and the capacities of an engine that has no refit. */
inline void FillDefaultCapacities(TestedEngineDetails &te, EngineID engine) { openttd_rust_fill_default_capacities(&te, engine.base()); }

/**
 * Draw the purchase info details of a vehicle at a given location.
 * @param left,right,y location where to draw the info
 * @param engine_number the engine of which to draw the info of
 * @return y after drawing all the text
 */
inline int DrawVehiclePurchaseInfo(int left, int right, int y, EngineID engine_number, const TestedEngineDetails &te) { return openttd_rust_draw_vehicle_purchase_info(left, right, y, engine_number.base(), &te); }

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

/**
 * Draws an image of a whole train
 * @param v         Front vehicle
 * @param r         Rect to draw at
 * @param selection Selected vehicle to draw a frame around
 * @param skip      Number of pixels to skip at the front (for scrolling)
 * @param drag_dest The vehicle another one is dragged over, \c VehicleID::Invalid() if none.
 */
inline void DrawTrainImage(const Vehicle *v, const Rect &r, VehicleID selection, EngineImageType image_type, int skip, VehicleID drag_dest = VehicleID::Invalid())
{
	openttd_rust_draw_vehicle_image(RustVehicle(v), &r, selection.base(), image_type, skip, drag_dest.base());
}

inline void DrawRoadVehImage(const Vehicle *v, const Rect &r, VehicleID selection, EngineImageType image_type, int skip = 0) { DrawVehicleImage(v, r, selection, image_type, skip); }
inline void DrawShipImage(const Vehicle *v, const Rect &r, VehicleID selection, EngineImageType image_type) { DrawVehicleImage(v, r, selection, image_type, 0); }
inline void DrawAircraftImage(const Vehicle *v, const Rect &r, VehicleID selection, EngineImageType image_type) { DrawVehicleImage(v, r, selection, image_type, 0); }

void ShowBuildVehicleWindow(TileIndex tile, VehicleType type);

/** Get the cargo subtype text from NewGRF for the vehicle details window. */
inline StringID GetCargoSubtypeText(const Vehicle *v) { return StringID{openttd_rust_cargo_subtype_text(RustVehicle(v))}; }

inline void ShowVehicleListWindow(const Vehicle *v) { openttd_rust_show_vehicle_list_window_shared_orders(RustVehicle(v)); }
inline void ShowVehicleListWindow(CompanyID company, VehicleType vehicle_type, StationID station) { openttd_rust_show_vehicle_list_window_station(company.base(), vehicle_type, station.base()); }
inline void ShowVehicleListWindow(CompanyID company, VehicleType vehicle_type, TileIndex depot_tile) { openttd_rust_show_vehicle_list_window_depot(company.base(), vehicle_type, depot_tile.base()); }

/**
 * Get the height of a single vehicle in the GUIs.
 * @param type the vehicle type to look at
 * @return the height
 */
inline uint GetVehicleHeight(VehicleType type)
{
	return (type == VEH_TRAIN || type == VEH_ROAD) ? 14 : 24;
}

/**
 * Get the width of a vehicle (including all parts of the consist) in pixels.
 * @param v Vehicle to get the width for.
 * @return Width of the vehicle.
 */
inline int GetVehicleWidth(const Vehicle *v, EngineImageType image_type) { return openttd_rust_vehicle_width(RustVehicle(v), image_type); }

VehicleCellSize GetVehicleImageCellSize(VehicleType type, EngineImageType image_type);

/**
 * Get WindowClass for vehicle list of given vehicle type
 * @param vt vehicle type to check
 * @return corresponding window class
 * @note works only for company buildable vehicle types
 */
inline WindowClass GetWindowClassForVehicleType(VehicleType vt)
{
	switch (vt) {
		default: NOT_REACHED();
		case VEH_TRAIN:    return WC_TRAINS_LIST;
		case VEH_ROAD:     return WC_ROADVEH_LIST;
		case VEH_SHIP:     return WC_SHIPS_LIST;
		case VEH_AIRCRAFT: return WC_AIRCRAFT_LIST;
	}
}

/* Unified window procedure */
void ShowVehicleViewWindow(const Vehicle *v);
/**
 * Dispatch a "vehicle selected" event if any window waits for it.
 * @param v selected vehicle;
 * @return did any window accept vehicle selection?
 */
inline bool VehicleClicked(const Vehicle *v)
{
	assert(v != nullptr);
	return openttd_rust_vehicle_clicked(RustVehicle(v)) != 0;
}
void StartStopVehicle(const Vehicle *v, bool texteffect);

void StopGlobalFollowVehicle(const Vehicle *v);

/**
 * Set the mouse cursor to look like a vehicle.
 * @param v Vehicle
 * @param image_type Type of vehicle image to use.
 */
inline void SetMouseCursorVehicle(const Vehicle *v, EngineImageType image_type) { openttd_rust_set_mouse_cursor_vehicle(RustVehicle(v), image_type); }
/**
 * Test if cargo icon overlays should be drawn.
 * @returns true iff cargo icon overlays should be drawn.
 */
inline bool ShowCargoIconOverlay() { return openttd_rust_show_cargo_icon_overlay() != 0; }
/** Shows the vehicle details window of the given vehicle. */
inline void ShowVehicleDetailsWindow(const Vehicle *v) { openttd_rust_show_vehicle_details_window(RustVehicle(v)); }

#endif /* VEHICLE_GUI_H */
