/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file world_generation_probe.hpp Native-test bridge to production Rust snow-line probe. */
#ifndef WORLD_GENERATION_PROBE_HPP
#define WORLD_GENERATION_PROBE_HPP
extern "C" {
uint8_t openttd_test_snow_line_highest();
}
#endif /* WORLD_GENERATION_PROBE_HPP */
