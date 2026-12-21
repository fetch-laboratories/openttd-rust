/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ship_yapf_ffi.h The ship's path cache, which the Rust ship pathfinding fills. */
#ifndef OPENTTD_RUST_SHIP_YAPF_FFI_H
#define OPENTTD_RUST_SHIP_YAPF_FFI_H
#include <stddef.h>
#include <stdint.h>
extern "C" {
struct OpenTTDShipPath;
/* The path a ship owner holds, reached through openttd_rust_ship_state_path; save errors occur
 * outside Rust frames. */
size_t openttd_rust_ship_path_size(const OpenTTDShipPath *);
uint8_t openttd_rust_ship_path_get(const OpenTTDShipPath *, size_t);
void openttd_rust_ship_path_set(OpenTTDShipPath *, size_t, uint8_t);
void openttd_rust_ship_path_push(OpenTTDShipPath *, uint8_t);
}
#endif
