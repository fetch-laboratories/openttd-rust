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
struct OpenTTDLandscapeGenerationServices;
const OpenTTDLandscapeGenerationServices &GetRustLandscapeGenerationServices() noexcept;
extern "C" {
void openttd_rust_initialize_landscape(const OpenTTDLandscapeGenerationServices *);
}
#endif /* RUST_LANDSCAPE_GENERATION_FFI_H */
