/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file world_generation_probe.hpp Native-test bridge to production Rust world-generation operations. */
#ifndef WORLD_GENERATION_PROBE_HPP
#define WORLD_GENERATION_PROBE_HPP
#include "../genworld.h"
#include "../rust/landscape_generation_ffi.h"
extern "C" {
void openttd_test_world_set_abort_callback(GWAbortProc *);
uint8_t openttd_test_snow_line_highest(const OpenTTDSharedServices *);
uint8_t openttd_test_load_heightmap_abi(const OpenTTDLandscapeGenerationServices *, const OpenTTDHeightmapInput *, uint8_t);
extern "C++" inline bool openttd_test_load_heightmap(const OpenTTDLandscapeGenerationServices *a0, const OpenTTDHeightmapInput *a1, uint8_t a2) { return openttd_test_load_heightmap_abi(a0, a1, a2) != 0; }
}
#endif /* WORLD_GENERATION_PROBE_HPP */
