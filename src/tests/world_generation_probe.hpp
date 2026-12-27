/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file world_generation_probe.hpp Native-test bridge to production Rust world-generation operations. */
#ifndef WORLD_GENERATION_PROBE_HPP
#define WORLD_GENERATION_PROBE_HPP
#include "../genworld.h"
#include "../rust/landscape_generation_ffi.h"
extern "C" {
void openttd_test_world_set_abort_callback(GWAbortProc *);
uint8_t openttd_test_snow_line_highest();
uint8_t openttd_test_load_heightmap(const OpenTTDLandscapeGenerationServices *, uint8_t, OpenTTDByteSpan);
}
#endif /* WORLD_GENERATION_PROBE_HPP */
