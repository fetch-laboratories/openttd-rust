/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_gui_ffi.h The pictures of vehicles and the details window, for the C++ windows. */
#ifndef RUST_VEHICLE_GUI_FFI_H
#define RUST_VEHICLE_GUI_FFI_H
#include "call_ffi.h"
#include "../vehicle_type.h"
#include <cstdint>
struct OpenTTDVehicle;
struct Rect;
extern "C" {
uint32_t OPENTTD_RUST_CALL openttd_rust_cargo_subtype_text(const OpenTTDVehicle *v);
/** Draws an image of a vehicle chain of any type. */
void OPENTTD_RUST_CALL openttd_rust_draw_vehicle_image(const OpenTTDVehicle *v, const Rect *r, uint32_t selection, EngineImageType image_type, int32_t skip, uint32_t drag_dest);
void OPENTTD_RUST_CALL openttd_rust_set_mouse_cursor_vehicle(const OpenTTDVehicle *v, EngineImageType image_type);
uint8_t OPENTTD_RUST_CALL openttd_rust_show_cargo_icon_overlay();
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_details_window(const OpenTTDVehicle *v);
int32_t OPENTTD_RUST_CALL openttd_rust_vehicle_width(const OpenTTDVehicle *v, EngineImageType image_type);
}
#endif /* RUST_VEHICLE_GUI_FFI_H */
