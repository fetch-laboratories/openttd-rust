/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file roadstop_resolver_ffi.h The Rust road stop scope record and the road stop exports C++ calls. */
#ifndef RUST_ROADSTOP_RESOLVER_FFI_H
#define RUST_ROADSTOP_RESOLVER_FFI_H
#include "../cargo_type.h"
#include "../road_type.h"
#include "../station_type.h"
#include "../tile_type.h"
struct BaseStation; struct RoadStopSpec;
struct ResolverObject; struct ScopeResolver; struct TownScopeResolver;
struct OpenTTDResolverObject; struct OpenTTDRoadStopResolverServices;
/* The scope record, defined once in Rust (`newgrf_roadstop.rs`); the C++ RoadStopScopeResolver
 * embeds it. Calls hold the game-state mutex. */
#include "abi-record-roadstop_resolver.h"
extern "C" {
void openttd_rust_roadstop_resolver_object(OpenTTDResolverObject *, OpenTTDRoadStopScopeResolver *);
TownScopeResolver *openttd_rust_roadstop_town(const OpenTTDRoadStopScopeResolver *, ResolverObject *);
ScopeResolver *openttd_rust_roadstop_scope(const OpenTTDRoadStopScopeResolver *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t);
uint32_t openttd_rust_roadstop_variable(OpenTTDRoadStopScopeResolver *, OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_roadstop_random_bits(const OpenTTDRoadStopScopeResolver *);
uint32_t openttd_rust_roadstop_random_triggers(const OpenTTDRoadStopScopeResolver *);
uint16_t openttd_rust_roadstop_callback(uint16_t, uint32_t, uint32_t, const RoadStopSpec *, OpenTTDBaseStation *, uint32_t, uint8_t, uint8_t, uint8_t, int32_t *, size_t);
void openttd_rust_animate_roadstop(uint32_t);
void openttd_rust_trigger_roadstop(OpenTTDBaseStation *, uint32_t, uint8_t, uint8_t);
void openttd_rust_roadstop_randomise(OpenTTDBaseStation *, uint32_t, uint8_t, uint8_t);
const RoadStopSpec *openttd_rust_roadstop_spec(uint32_t);
int16_t openttd_rust_roadstop_allocate(const RoadStopSpec *, OpenTTDBaseStation *);
void openttd_rust_roadstop_assign(const RoadStopSpec *, OpenTTDBaseStation *, uint8_t);
void openttd_rust_roadstop_deallocate(OpenTTDBaseStation *, uint8_t);
void openttd_rust_roadstop_cache(OpenTTDBaseStation *);
}
#endif
