/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_gui_ffi.h The pictures of vehicles and the vehicle windows, for the C++ windows. */
#ifndef RUST_VEHICLE_GUI_FFI_H
#define RUST_VEHICLE_GUI_FFI_H
#include "call_ffi.h"
#include "../vehicle_type.h"
#include <cstdint>
struct OpenTTDVehicle;
struct Rect;
struct OpenTTDWindow;
struct VehicleCellSize;
extern "C" {
/** Draws an image of a vehicle chain of any type. */
void OPENTTD_RUST_CALL openttd_rust_draw_vehicle_image(const OpenTTDVehicle *v, const Rect *r, uint32_t selection, EngineImageType image_type, int32_t skip, uint32_t drag_dest);
void OPENTTD_RUST_CALL openttd_rust_get_vehicle_image_cell_size(uint8_t type, uint8_t image_type, VehicleCellSize *out);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_shared_orders(const OpenTTDVehicle *v);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_refit_window(const OpenTTDVehicle *v, uint8_t order, OpenTTDWindow *parent, bool auto_refit);
}
#endif /* RUST_VEHICLE_GUI_FFI_H */
