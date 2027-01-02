/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_resolver_ffi.h The station resolver table and callback export C++ calls. */
#ifndef RUST_STATION_RESOLVER_FFI_H
#define RUST_STATION_RESOLVER_FFI_H
#include "animation_ffi.h"
#include "cargo_storage_ffi.h"
#include "../cargo_type.h"
#include "../direction_type.h"
#include "../tile_type.h"
struct BaseStation; struct StationSpec; struct OpenTTDCommandCost;
struct OpenTTDStationResolverServices;
const OpenTTDStationResolverServices &GetStationResolverServices() noexcept;
extern "C" {
const OpenTTDStationResolverServices *openttd_rust_station_resolver_exchange(const OpenTTDStationResolverServices *);
uint16_t openttd_rust_station_callback(uint16_t, uint32_t, uint32_t, const StationSpec *, OpenTTDBaseStation *, uint32_t, int32_t *, size_t);
}
#endif
