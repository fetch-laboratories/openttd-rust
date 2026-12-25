/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file type_registry_ffi.h The rail and road type registry (`type_registry.rs`): the table C++
 * fills for it, and its exports. NewGRF loading resets and rebuilds the types outside the game
 * loop and command execution. C++ reads the types, the sorted lists and the four masks in place
 * through references to Rust's statics. No Rust borrow crosses a callback. */
#ifndef RUST_TYPE_REGISTRY_FFI_H
#define RUST_TYPE_REGISTRY_FFI_H
#include "services_ffi.h"
#include "../rail_type.h"
#include "../road_type.h"
#include "rust_vector.h"
#include "abi-table-type_registry.h"
struct GRFFile;
const OpenTTDTypeRegistryServices &GetRustTypeRegistryServices() noexcept;
extern "C" {
OpenTTDRailTypeInfo *openttd_rust_railtypes();
OpenTTDRoadTypeInfo *openttd_rust_roadtypes();
RustVector<RailType> *openttd_rust_sorted_railtypes();
RustVector<RoadType> *openttd_rust_sorted_roadtypes();
uint64_t *openttd_rust_rail_hidden_mask();
uint64_t *openttd_rust_road_hidden_mask();
uint64_t *openttd_rust_road_mask();
uint64_t *openttd_rust_tram_mask();
RailType openttd_rust_rail_by_label(uint32_t, bool);
RoadType openttd_rust_road_by_label(uint32_t, bool);
RailType openttd_rust_rail_translate(uint8_t, const GRFFile *);
RoadType openttd_rust_road_translate(RoadTramType, uint8_t, const GRFFile *);
uint8_t openttd_rust_rail_reverse(RailType, const GRFFile *);
uint8_t openttd_rust_road_reverse(RoadType, const GRFFile *);
void openttd_rust_rail_saved_clear();
void openttd_rust_road_saved_clear();
}
#endif
