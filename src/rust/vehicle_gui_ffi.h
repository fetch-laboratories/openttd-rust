/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_gui_ffi.h The pictures of vehicles and the details window, for the C++ windows. */
#ifndef RUST_VEHICLE_GUI_FFI_H
#define RUST_VEHICLE_GUI_FFI_H
#include "call_ffi.h"
#include "../vehicle_type.h"
#include <cstdint>
struct OpenTTDVehicle;
struct Listing;
struct Rect;
extern "C" {
uint32_t OPENTTD_RUST_CALL openttd_rust_cargo_subtype_text(const OpenTTDVehicle *v);
/** Draws an image of a vehicle chain of any type. */
void OPENTTD_RUST_CALL openttd_rust_draw_vehicle_image(const OpenTTDVehicle *v, const Rect *r, uint32_t selection, EngineImageType image_type, int32_t skip, uint32_t drag_dest);
void OPENTTD_RUST_CALL openttd_rust_set_mouse_cursor_vehicle(const OpenTTDVehicle *v, EngineImageType image_type);
uint8_t OPENTTD_RUST_CALL openttd_rust_show_cargo_icon_overlay();
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_depot(uint8_t company, uint8_t vehicle_type, uint32_t depot_tile);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_shared_orders(const OpenTTDVehicle *v);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_station(uint8_t company, uint8_t vehicle_type, uint16_t station);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_details_window(const OpenTTDVehicle *v);
uint8_t OPENTTD_RUST_CALL openttd_rust_vehicle_clicked(const OpenTTDVehicle *v);
/** The entry of the last grouping of a type of vehicle list and a vehicle type. */
uint8_t *OPENTTD_RUST_CALL openttd_rust_vehicle_list_grouping(uint8_t type, uint8_t vehicle_type);
/** The entry of the last sort order of a grouping and a vehicle type. */
Listing *OPENTTD_RUST_CALL openttd_rust_vehicle_list_sorting(uint8_t grouping, uint8_t vehicle_type);
uint8_t OPENTTD_RUST_CALL openttd_rust_vehicle_name_sorter(const OpenTTDVehicle *a, const OpenTTDVehicle *b);
/** Forget the names that the sorter keeps, as names could change. */
void OPENTTD_RUST_CALL openttd_rust_vehicle_name_sorter_reset();
int32_t OPENTTD_RUST_CALL openttd_rust_vehicle_width(const OpenTTDVehicle *v, EngineImageType image_type);
}
#endif /* RUST_VEHICLE_GUI_FFI_H */
