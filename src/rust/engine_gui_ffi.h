/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_gui_ffi.h What of the engines the C++ windows show in Rust (`engine_gui.rs`, `build_vehicle_gui/build_window.rs`). */

#ifndef RUST_ENGINE_GUI_FFI_H
#define RUST_ENGINE_GUI_FFI_H

#include "call_ffi.h"
#include "string_sink_ffi.h"

extern "C" {
uint32_t OPENTTD_RUST_CALL openttd_rust_get_engine_category_name(uint16_t engine);
void openttd_rust_get_engine_info_string(uint16_t engine, OpenTTDRustStringSink sink, void *target);
void OPENTTD_RUST_CALL openttd_rust_show_build_vehicle_window(uint32_t tile, uint8_t type);
}

#endif /* RUST_ENGINE_GUI_FFI_H */
