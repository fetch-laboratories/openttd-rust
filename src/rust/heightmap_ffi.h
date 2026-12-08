/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file heightmap_ffi.h One heightmap read: native codecs, Rust input policy. */
#ifndef RUST_HEIGHTMAP_FFI_H
#define RUST_HEIGHTMAP_FFI_H
#include "services_ffi.h"
#include <cstddef>
#include <cstdint>
#include "../gfx_type.h"
enum OpenTTDHeightmapDecode : uint8_t { OPENTTD_HEIGHTMAP_OK, OPENTTD_HEIGHTMAP_NOT_FOUND, OPENTTD_HEIGHTMAP_FAILED };
/* libpng results after png_read_png; rows and RGB palette triples live until finish. */
struct OpenTTDHeightmapPng {
	uint32_t width, height;
	const uint8_t *const *rows;
	const uint8_t *palette;
	int32_t palette_size;
	uint8_t channels, bit_depth;
	bool has_palette;
};
/* BmpInfo and BmpData fields; palette and bitmap live until finish. */
struct OpenTTDHeightmapBmp {
	uint32_t width, height, palette_size;
	const Colour *palette;
	size_t palette_len;
	const uint8_t *bitmap;
	uint16_t bpp;
};
/* Each decode is one native call; no libpng longjmp or C++ exception leaves it.
 * source returns _file_to_saveload's type and fixes its name as the file to read;
 * finish releases every codec resource and may run when none was acquired. */
struct OpenTTDHeightmapInput {
	void *context;
	uint8_t (*source)(void *) noexcept OPENTTD_SERVICE_DEFAULT(source);
	uint8_t (*png)(void *, OpenTTDHeightmapPng *) noexcept OPENTTD_SERVICE_DEFAULT(png);
	uint8_t (*bmp_header)(void *, OpenTTDHeightmapBmp *) noexcept OPENTTD_SERVICE_DEFAULT(bmp_header);
	bool (*bmp_bitmap)(void *, OpenTTDHeightmapBmp *) noexcept OPENTTD_SERVICE_DEFAULT(bmp_bitmap);
	void (*finish)(void *) noexcept OPENTTD_SERVICE_DEFAULT(finish);
};
extern "C" uint8_t openttd_rust_heightmap_dimensions_abi(const OpenTTDHeightmapInput *, uint8_t, uint32_t *, uint32_t *);
extern "C++" inline bool openttd_rust_heightmap_dimensions(const OpenTTDHeightmapInput *a0, uint8_t a1, uint32_t *a2, uint32_t *a3) { return openttd_rust_heightmap_dimensions_abi(a0, a1, a2, a3) != 0; }
#endif /* RUST_HEIGHTMAP_FFI_H */
