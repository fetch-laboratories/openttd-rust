/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_spatial_fixture.hpp Fixture-only calls into the selected Rust owners. */
#ifndef STATION_SPATIAL_FIXTURE_HPP
#define STATION_SPATIAL_FIXTURE_HPP
#include "../rust/services_ffi.h"
extern "C" {
void openttd_test_station_tree_sequence(const OpenTTDSharedServices *, void *, void (*)(void *, uint32_t, uint16_t));
void openttd_test_station_insert(const OpenTTDSharedServices *, OpenTTDBaseStation *);
}
#endif
