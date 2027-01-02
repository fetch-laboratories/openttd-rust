/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file airport_resolver_ffi.h Stack contexts and typed airport runtime services. */
#ifndef RUST_AIRPORT_RESOLVER_FFI_H
#define RUST_AIRPORT_RESOLVER_FFI_H
#include "station_ffi.h"
#include "newgrf_storage_ffi.h"
#include "../map_type.h"
struct OpenTTDSharedServices;
struct AirportSpec; struct AirportTileSpec;
struct Town;
enum VehicleType : uint8_t;
struct ScopeResolver; struct TownScopeResolver; struct ResolverObject; struct OpenTTDVehicleServices; struct OpenTTDEngine; struct OpenTTDVehicle;
struct OpenTTDResolverObject;
/* The scope record, defined once in Rust (`newgrf_airport.rs`); the C++ AirportScopeResolver
 * embeds it. Calls hold the game-state mutex. */
#include "abi-record-airport_resolver.h"
struct OpenTTDAirportResolverServices;
const OpenTTDAirportResolverServices &GetAirportResolverServices() noexcept;
extern "C" {
const OpenTTDAirportResolverServices *openttd_rust_airport_exchange(const OpenTTDAirportResolverServices *);
uint8_t openttd_rust_is_hangar_abi(uint32_t, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_is_hangar(uint32_t a0, const OpenTTDAirportResolverServices *a1) { return openttd_rust_is_hangar_abi(a0, a1) != 0; }
uint32_t openttd_rust_station_airport_get_hangar_tile(const OpenTTDBaseStation *, uint32_t);
uint32_t openttd_rust_station_airport_get_num_hangars(const OpenTTDBaseStation *);
const AirportSpec *openttd_rust_airport_spec(uint8_t);
void openttd_rust_airport_scope_new(OpenTTDAirportScopeResolver *, uint32_t, OpenTTDBaseStation *, const AirportSpec *, uint8_t);
void openttd_rust_storage_airport(const OpenTTDAirportScopeResolver *, const OpenTTDResolverObject *, uint32_t, int32_t);
}
#endif
