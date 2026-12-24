/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file water_regions_ffi.h Rust water-region cache owner and visitor boundary. */
#ifndef OPENTTD_RUST_WATER_REGIONS_FFI_H
#define OPENTTD_RUST_WATER_REGIONS_FFI_H
#include <stdint.h>
#include "call_ffi.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct OpenTTDWaterRegions OpenTTDWaterRegions;
/* An owner for a probe's own map, destroyed once. Each call holds its owner only until it returns. */
OpenTTDWaterRegions *OPENTTD_RUST_CALL openttd_rust_water_new(const struct OpenTTDSharedServices *, uint32_t, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_water_destroy(OpenTTDWaterRegions *);
void OPENTTD_RUST_CALL openttd_rust_water_invalidate(OpenTTDWaterRegions *, const struct OpenTTDSharedServices *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_water_print_debug_info(OpenTTDWaterRegions *, const struct OpenTTDSharedServices *, uint32_t);
#ifdef __cplusplus
/* The current map's owner, which Map::Allocate replaces; null before the first. */
OpenTTDWaterRegions *OPENTTD_RUST_CALL openttd_rust_water_regions() noexcept;
}
#endif
#endif /* OPENTTD_RUST_WATER_REGIONS_FFI_H */
