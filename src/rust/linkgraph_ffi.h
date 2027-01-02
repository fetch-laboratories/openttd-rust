/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file linkgraph_ffi.h Rust-owned contents of the live link graphs. */
#ifndef OPENTTD_RUST_LINKGRAPH_FFI_H
#define OPENTTD_RUST_LINKGRAPH_FFI_H

#include <stdint.h>
#include <stddef.h>
#include "call_ffi.h"
#include "../timer/timer_game_economy.h"
#include "rust_vector.h"
#include <atomic>
struct RustPoolCore;
struct RustPoolDescriptor;
#include "abi-record-linkgraph_settings.h"
#include "abi-record-station_service.h"
#ifdef __cplusplus
extern "C" {
#endif
RustPoolCore *openttd_rust_linkgraph_pool();
#ifdef __cplusplus
}
#endif
#endif /* OPENTTD_RUST_LINKGRAPH_FFI_H */
