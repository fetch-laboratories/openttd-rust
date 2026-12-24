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
struct ScopeResolver; struct TownScopeResolver; struct ResolverObject; struct AirportFTAClass; struct OpenTTDVehicleServices; struct OpenTTDEngine; struct OpenTTDVehicle;
struct OpenTTDResolverObject;
/* The scope records, defined once in Rust (`newgrf_airport.rs`); the C++ AirportScopeResolver
 * and AirportTileScopeResolver embed them. Calls hold the game-state mutex. */
#include "abi-record-airport_resolver.h"
struct OpenTTDAirportResolverServices {
	OpenTTDPersistentStorage *(*airport_psa)(const OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(airport_psa);
	const AirportFTAClass *dummy_fta;
	const AirportSpec *dummy_spec;
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	uint8_t (*fta_heading)(const AirportFTAClass *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(fta_heading);
	uint8_t (*fta_position)(const AirportFTAClass *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(fta_position);
	uint8_t (*layout)(const OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(layout);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	void (*set_airport_psa)(OpenTTDBaseStation *, PersistentStorage *) noexcept OPENTTD_SERVICE_DEFAULT(set_airport_psa);
	const OpenTTDSharedServices *shared;
	const OpenTTDStorageServices *storage;
	const OpenTTDVehicleServices *vehicles;
};
const OpenTTDAirportResolverServices &GetAirportResolverServices() noexcept;
extern "C" {
const OpenTTDAirportResolverServices *openttd_rust_airport_exchange(const OpenTTDAirportResolverServices *);
uint8_t openttd_rust_can_engine_use_station_abi(uint16_t, const OpenTTDBaseStation *, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_can_engine_use_station(uint16_t a0, const OpenTTDBaseStation *a1, const OpenTTDAirportResolverServices *a2) { return openttd_rust_can_engine_use_station_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_can_vehicle_use_station_abi(const OpenTTDVehicle *, const OpenTTDBaseStation *, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_can_vehicle_use_station(const OpenTTDVehicle *a0, const OpenTTDBaseStation *a1, const OpenTTDAirportResolverServices *a2) { return openttd_rust_can_vehicle_use_station_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_is_hangar_abi(uint32_t, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_is_hangar(uint32_t a0, const OpenTTDAirportResolverServices *a1) { return openttd_rust_is_hangar_abi(a0, a1) != 0; }
const AirportSpec *openttd_rust_station_airport_get_spec(const OpenTTDBaseStation *);
uint32_t openttd_rust_station_airport_get_hangar_tile(const OpenTTDBaseStation *, uint32_t);
uint32_t openttd_rust_station_airport_get_hangar_num(const OpenTTDBaseStation *, uint32_t);
uint32_t openttd_rust_station_airport_get_num_hangars(const OpenTTDBaseStation *);
const AirportSpec *openttd_rust_airport_spec(uint8_t);
uint8_t openttd_rust_airport_available_abi(const AirportSpec *, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_airport_available(const AirportSpec *a0, const OpenTTDAirportResolverServices *a1) { return openttd_rust_airport_available_abi(a0, a1) != 0; }
uint8_t openttd_rust_airport_in_bounds_abi(const AirportSpec *, uint8_t, uint32_t, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_airport_in_bounds(const AirportSpec *a0, uint8_t a1, uint32_t a2, const OpenTTDAirportResolverServices *a3) { return openttd_rust_airport_in_bounds_abi(a0, a1, a2, a3) != 0; }
void openttd_rust_animate_airport(uint32_t);
uint8_t openttd_rust_trigger_airport_tile_abi(OpenTTDBaseStation *, uint32_t, uint8_t);
extern "C++" inline bool openttd_rust_trigger_airport_tile(OpenTTDBaseStation *a0, uint32_t a1, uint8_t a2) { return openttd_rust_trigger_airport_tile_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_trigger_airport_abi(OpenTTDBaseStation *, uint8_t, uint8_t);
extern "C++" inline bool openttd_rust_trigger_airport(OpenTTDBaseStation *a0, uint8_t a1, uint8_t a2) { return openttd_rust_trigger_airport_abi(a0, a1, a2) != 0; }
void openttd_rust_airport_scope_new(OpenTTDAirportScopeResolver *, uint32_t, OpenTTDBaseStation *, const AirportSpec *, uint8_t);
void openttd_rust_airport_resolver_object(OpenTTDResolverObject *, const OpenTTDAirportScopeResolver *);
TownScopeResolver *openttd_rust_airport_town(const OpenTTDAirportScopeResolver *, ResolverObject *);
ScopeResolver *openttd_rust_airport_scope(const OpenTTDAirportScopeResolver *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t);
void openttd_rust_storage_airport(const OpenTTDAirportScopeResolver *, const OpenTTDResolverObject *, uint32_t, int32_t);
uint32_t openttd_rust_airport_variable(const OpenTTDAirportScopeResolver *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_airport_random_bits(const OpenTTDAirportScopeResolver *);
void openttd_rust_airport_tile_scope_new(OpenTTDAirportTileScopeResolver *, const AirportTileSpec *, uint32_t, OpenTTDBaseStation *);
void openttd_rust_airport_tile_resolver_object(OpenTTDResolverObject *, const OpenTTDAirportTileScopeResolver *, OpenTTDAirportScopeResolver *);
ScopeResolver *openttd_rust_airport_tile_scope(ScopeResolver *, ScopeResolver *, ScopeResolver *, uint8_t);
uint32_t openttd_rust_airport_tile_variable(const OpenTTDAirportTileScopeResolver *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_airport_tile_random_bits(const OpenTTDAirportTileScopeResolver *);
uint8_t openttd_rust_airport_translate_tile(uint8_t);
}
#endif
