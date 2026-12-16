/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file town_data_ffi.h Town-data import: native file and JSON operations, Rust import policy. */
#ifndef RUST_TOWN_DATA_FFI_H
#define RUST_TOWN_DATA_FFI_H
#include "town_founding_ffi.h"
struct OpenTTDTownDataFrame;
enum OpenTTDTownDataFeatureStatus : uint8_t { OPENTTD_TOWN_DATA_OK, OPENTTD_TOWN_DATA_END, OPENTTD_TOWN_DATA_MALFORMED, OPENTTD_TOWN_DATA_NAMED_MALFORMED };
/* One validated feature; the native frame keeps its name until the next feature call. */
struct OpenTTDTownDataFeature { uint32_t population; float x, y; bool city; };
/** The town-data import table, defined in town_data_table.h. */
struct OpenTTDTownDataServices;
extern "C" void openttd_rust_load_town_data(const OpenTTDTownDataServices *, OpenTTDTownDataFrame *, uint8_t);
#endif /* RUST_TOWN_DATA_FFI_H */
