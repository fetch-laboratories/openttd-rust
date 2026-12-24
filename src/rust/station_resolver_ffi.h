/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_resolver_ffi.h The Rust station scope record and the station table C++ fills. */
#ifndef RUST_STATION_RESOLVER_FFI_H
#define RUST_STATION_RESOLVER_FFI_H
#include "animation_ffi.h"
#include "cargo_storage_ffi.h"
#include "../cargo_type.h"
#include "../direction_type.h"
#include "../tile_type.h"
struct BaseStation; struct StationSpec; struct OpenTTDCommandCost;
struct ScopeResolver; struct TownScopeResolver; struct ResolverObject; struct SpriteGroup; struct Town;
struct OpenTTDResolverObject;
/* The scope record, defined once in Rust (`newgrf_station.rs`); the C++ StationScopeResolver
 * embeds it. Calls hold the game-state mutex. */
#include "abi-record-station_resolver.h"
struct OpenTTDStationResolverServices;
const OpenTTDStationResolverServices &GetStationResolverServices() noexcept;
extern "C" {
const OpenTTDStationResolverServices *openttd_rust_station_resolver_exchange(const OpenTTDStationResolverServices *);
void openttd_rust_station_scope_new(OpenTTDStationScopeResolver *, const StationSpec *, OpenTTDBaseStation *, uint32_t);
void openttd_rust_station_resolver_object(OpenTTDResolverObject *, OpenTTDStationScopeResolver *);
TownScopeResolver *openttd_rust_station_town_scope(const OpenTTDStationScopeResolver *, ResolverObject *);
ScopeResolver *openttd_rust_station_scope(const OpenTTDStationScopeResolver *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t);
uint32_t openttd_rust_station_variable(OpenTTDStationScopeResolver *, OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_station_random_bits(const OpenTTDStationScopeResolver *);
uint32_t openttd_rust_station_random_triggers(const OpenTTDStationScopeResolver *);
void openttd_rust_station_randomisation(OpenTTDBaseStation *, uint32_t, uint8_t, uint8_t);
void openttd_rust_animate_station(uint32_t);
void openttd_rust_trigger_station(OpenTTDBaseStation *, uint32_t, uint8_t, uint8_t);
uint16_t openttd_rust_station_callback(uint16_t, uint32_t, uint32_t, const StationSpec *, OpenTTDBaseStation *, uint32_t, int32_t *, size_t);
const StationSpec *openttd_rust_station_spec(uint32_t);
void openttd_rust_station_slope_check(OpenTTDCommandCost *, uint32_t, uint32_t, const StationSpec *, uint8_t, uint8_t, uint8_t);
}
#endif
