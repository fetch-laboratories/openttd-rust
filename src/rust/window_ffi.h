/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file window_ffi.h Native window entries that Rust calls, bound once for the process. */
#ifndef RUST_WINDOW_FFI_H
#define RUST_WINDOW_FFI_H
#include <cstdint>
struct OpenTTDWindow;
struct ViewportRecord;
#include "abi-table-window.h"
extern "C" void openttd_rust_window_bind(const OpenTTDWindowServices *services);
#endif /* RUST_WINDOW_FFI_H */
