/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file debug_ffi.h Rust's debug output (debug.rs), which debug.cpp gives the C++ callers of debug.h. */
#ifndef RUST_DEBUG_FFI_H
#define RUST_DEBUG_FFI_H
#include "byte_span_ffi.h"
#include "string_sink_ffi.h"
/** The function that prints every debug line, which a fixture replaces. */
using OpenTTDDebugPrint = void(OpenTTDByteSpan category, int level, OpenTTDByteSpan message) noexcept;
extern "C" {
void openttd_rust_debug_facility_names(OpenTTDRustStringSink sink, void *target);
void openttd_rust_debug_print(OpenTTDByteSpan category, int level, OpenTTDByteSpan message);
void openttd_rust_debug_reconsider_send_remote_messages();
void openttd_rust_set_debug_string(OpenTTDByteSpan s, OpenTTDRustStringSink error_func, void *target);
}
#endif /* RUST_DEBUG_FFI_H */
