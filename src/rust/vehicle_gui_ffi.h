/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_gui_ffi.h The pictures of vehicles and the vehicle windows, for the C++ windows. */
#ifndef RUST_VEHICLE_GUI_FFI_H
#define RUST_VEHICLE_GUI_FFI_H
#include "call_ffi.h"
#include "../vehicle_type.h"
#include <cstddef>
#include <cstdint>
struct Group;
struct OpenTTDVehicle;
struct Rect;
struct OpenTTDWindow;
extern "C" {
/** Fills the empty tree of groups `list` by functions that add a group with its indentation level, read that level at a place, and store the bitmask of where the levels continue there. */
void OPENTTD_RUST_CALL openttd_rust_build_gui_group_list(void *list, bool fold, uint8_t owner, uint8_t veh_type, void (*push)(void *list, const Group *group, uint8_t indent) noexcept, uint8_t (*indent)(const void *list, size_t place) noexcept, void (*set_level_mask)(void *list, size_t place, uint16_t level_mask) noexcept);
/** Draws an order in the order GUI (`order_gui.cpp`, retires in #1512 PR 5). */
void OPENTTD_RUST_CALL openttd_rust_draw_order_string(const OpenTTDVehicle *v, uint8_t order_index, int32_t y, bool selected, int32_t left, int32_t middle, int32_t right);
/** Draws an image of a vehicle chain of any type. */
void OPENTTD_RUST_CALL openttd_rust_draw_vehicle_image(const OpenTTDVehicle *v, const Rect *r, uint32_t selection, EngineImageType image_type, int32_t skip, uint32_t drag_dest);
void OPENTTD_RUST_CALL openttd_rust_set_mouse_cursor_vehicle(const OpenTTDVehicle *v, EngineImageType image_type);
uint8_t OPENTTD_RUST_CALL openttd_rust_show_cargo_icon_overlay();
void OPENTTD_RUST_CALL openttd_rust_show_timetable_window(const OpenTTDVehicle *v);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_depot(uint8_t company, uint8_t vehicle_type, uint32_t depot_tile);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_list_window_shared_orders(const OpenTTDVehicle *v);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_refit_window(const OpenTTDVehicle *v, uint8_t order, OpenTTDWindow *parent, bool auto_refit);
void OPENTTD_RUST_CALL openttd_rust_show_vehicle_view_window(const OpenTTDVehicle *v);
void OPENTTD_RUST_CALL openttd_rust_start_stop_vehicle(const OpenTTDVehicle *v, bool texteffect);
uint8_t OPENTTD_RUST_CALL openttd_rust_vehicle_clicked(const OpenTTDVehicle *v);
}
#endif /* RUST_VEHICLE_GUI_FFI_H */
