/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file heightmap.h Functions related to creating heightmaps from files. */

#ifndef HEIGHTMAP_H
#define HEIGHTMAP_H

#include "fileio_type.h"
#include "rust/services_ffi.h"
#include "rust/string_services.h"

/**
 * Order of these enums has to be the same as in lang/english.txt
 * Otherwise you will get inconsistent behaviour.
 */
enum HeightmapRotation : uint8_t {
	HM_COUNTER_CLOCKWISE, ///< Rotate the map counter clockwise 45 degrees
	HM_CLOCKWISE,         ///< Rotate the map clockwise 45 degrees
};
static_assert(HM_COUNTER_CLOCKWISE == 0 && HM_CLOCKWISE == 1); // heightmap.rs numbers these.

extern "C" uint8_t openttd_rust_heightmap_dimensions(uint8_t dft, OpenTTDByteSpan filename, uint32_t *x, uint32_t *y);

/**
 * Get the dimensions of a heightmap. The body is Rust (`heightmap.rs`).
 * @param dft Type of image file.
 * @param filename to query
 * @param[out] x dimension x
 * @param[out] y dimension y
 * @return Returns false if loading of the image failed.
 */
inline bool GetHeightmapDimensions(DetailedFileType dft, std::string_view filename, uint *x, uint *y) { return openttd_rust_heightmap_dimensions(dft, RustByteSpan(filename), x, y) != 0; }

#endif /* HEIGHTMAP_H */
