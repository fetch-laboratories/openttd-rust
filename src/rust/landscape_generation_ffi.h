/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file landscape_generation_ffi.h Typed synchronous generation owner boundary. */
#ifndef RUST_LANDSCAPE_GENERATION_FFI_H
#define RUST_LANDSCAPE_GENERATION_FFI_H
#include "ground_ffi.h"
#include "landscape_loop_ffi.h"
#include "landscape_command_ffi.h"
#include "heightmap_ffi.h"
#include "../genworld.h"
#include "../fileio_type.h"
struct OpenTTDGenerationFrame;
struct OpenTTDGenerationLoop { OpenTTDTreeLoopSettings settings; const OpenTTDLandscapeLoopServices *services; };
/** Uninterpreted stack capacity for one RunTileLoop's native tables. */
struct alignas(16) OpenTTDGenerationLoopStorage { std::byte storage[1024]; };
struct OpenTTDTerrainTemplate { uint32_t width, height; const uint8_t *data; };
/* Native map storage remains canonical. The immutable tables outlive each call;
 * leaves do not yield or retain pointers. No raw-map descriptor is authorized. */
struct OpenTTDLandscapeGenerationServices {
	const OpenTTDSharedServices *shared;
	const OpenTTDClearServices *clear;
	const OpenTTDWaterGroundServices *water;
	const OpenTTDTreeServices *trees;
	const OpenTTDLandscapeCommandServices *landscape_commands;
	const OpenTTDWaterCommandServices *water_commands;
	bool (*set_progress)(OpenTTDGenerationFrame *, GenWorldProgress, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(set_progress);
	bool (*increase_progress)(OpenTTDGenerationFrame *, GenWorldProgress) noexcept OPENTTD_SERVICE_DEFAULT(increase_progress);
	const OpenTTDGenerationLoop *(*begin_loop)(OpenTTDGenerationLoopStorage *) noexcept OPENTTD_SERVICE_DEFAULT(begin_loop);
	void (*end_loop)(OpenTTDGenerationLoopStorage *) noexcept OPENTTD_SERVICE_DEFAULT(end_loop);
	OpenTTDTerrainTemplate (*terrain_template)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(terrain_template);
	const DetailedFileType *file_to_saveload_detailed;
};
const OpenTTDLandscapeGenerationServices &GetRustLandscapeGenerationServices() noexcept;
extern "C" {
void openttd_rust_initialize_landscape(const OpenTTDLandscapeGenerationServices *);
}
#endif /* RUST_LANDSCAPE_GENERATION_FFI_H */
