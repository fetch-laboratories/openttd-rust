/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_gui_ffi.h The lists of engines and their details in Rust (`build_vehicle_gui.rs`, `engine_gui.rs`), for the C++ windows. */

#ifndef RUST_ENGINE_GUI_FFI_H
#define RUST_ENGINE_GUI_FFI_H

#include "call_ffi.h"
#include "string_sink_ffi.h"

struct GUIEngineListItem;
struct OpenTTDEngineList;
struct OpenTTDWindow;
struct TestedEngineDetails;

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_display_vehicle_sort_drop_down(OpenTTDWindow *w, uint8_t vehicle_type, int32_t selected, int32_t button);
void OPENTTD_RUST_CALL openttd_rust_draw_engine_list(const OpenTTDEngineList *list);
int32_t OPENTTD_RUST_CALL openttd_rust_draw_vehicle_purchase_info(int32_t left, int32_t right, int32_t y, uint16_t engine_number, const TestedEngineDetails *te);
void OPENTTD_RUST_CALL openttd_rust_eng_list_sort(GUIEngineListItem *items, size_t count, uint8_t type, uint8_t criterion, bool direction, size_t begin, size_t num_items);
uint32_t OPENTTD_RUST_CALL openttd_rust_engine_sort_string(uint8_t type, uint8_t criterion);
void OPENTTD_RUST_CALL openttd_rust_fill_default_capacities(TestedEngineDetails *te, uint16_t engine);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_engine_category_name(uint16_t engine);
void openttd_rust_get_engine_info_string(uint16_t engine, OpenTTDRustStringSink sink, void *target);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_engine_list_height(uint8_t type);
uint8_t openttd_rust_get_newgrf_additional_text(uint16_t engine, OpenTTDRustStringSink sink, void *target);
size_t OPENTTD_RUST_CALL openttd_rust_gui_engine_list_add_children(GUIEngineListItem *dst, size_t capacity, const GUIEngineListItem *src, size_t count);
void OPENTTD_RUST_CALL openttd_rust_sort_train_engines_then_wagons(GUIEngineListItem *items, size_t count);
}

#endif /* RUST_ENGINE_GUI_FFI_H */
