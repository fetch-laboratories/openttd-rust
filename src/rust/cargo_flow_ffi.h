/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargo_flow_ffi.h Rust flow maps. */
#ifndef RUST_CARGO_FLOW_FFI_H
#define RUST_CARGO_FLOW_FFI_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct OpenTTDCargoFlowMap OpenTTDCargoFlowMap;
/* Calls are serial, under the game-state mutex. */
uint32_t openttd_rust_flow_map_get_flow_via(const OpenTTDCargoFlowMap *map, uint16_t via);
#ifdef __cplusplus
}
#endif
#endif /* RUST_CARGO_FLOW_FFI_H */
