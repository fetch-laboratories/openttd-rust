/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file airport_resolver_ffi.h Stack contexts and typed airport runtime services. */
#ifndef RUST_AIRPORT_RESOLVER_FFI_H
#define RUST_AIRPORT_RESOLVER_FFI_H
#include "station_ffi.h"
#include "newgrf_storage_ffi.h"
#include "../map_type.h"
struct OpenTTDSharedServices;
struct AirportSpec; struct AirportTileSpec; struct OrthogonalTileArea;
struct Town;
enum VehicleType : uint8_t;
struct ScopeResolver; struct TownScopeResolver; struct ResolverObject; struct AirportFTAClass; struct OpenTTDVehicleServices; struct OpenTTDEngine; struct OpenTTDVehicle;
struct OpenTTDResolverObject; enum TTDPAirportType : uint8_t;
/* The scope records, defined once in Rust (`newgrf_airport.rs`); the C++ AirportScopeResolver
 * and AirportTileScopeResolver embed them. Calls hold the game-state mutex. */
#include "abi-record-airport_resolver.h"
struct OpenTTDAirportResolverServices {
	OrthogonalTileArea *(*airport)(Station *) noexcept OPENTTD_SERVICE_DEFAULT(airport);
	OpenTTDStorage256 *(*airport_psa)(const BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(airport_psa);
	uint8_t (*animation_special_flags)(const AirportTileSpec *) noexcept OPENTTD_SERVICE_DEFAULT(animation_special_flags);
	uint8_t (*animation_triggers)(const AirportTileSpec *) noexcept OPENTTD_SERVICE_DEFAULT(animation_triggers);
	const AirportSpec *(*base_spec)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(base_spec);
	Station *(*by_tile)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(by_tile);
	uint8_t (*catchment)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(catchment);
	size_t (*depot_count)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(depot_count);
	TileIndexDiffC (*depot_offset)(const AirportSpec *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_offset);
	const AirportFTAClass *dummy_fta;
	const AirportSpec *dummy_spec;
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	const AirportFTAClass *(*fta)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(fta);
	uint8_t (*fta_heading)(const AirportFTAClass *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(fta_heading);
	uint8_t (*fta_position)(const AirportFTAClass *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(fta_position);
	Station *(*get_station)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(get_station);
	uint32_t (*hangar_tile)(const BaseStation *, uint32_t, const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(hangar_tile);
	bool (*has_hangar)(const BaseStation *, const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(has_hangar);
	uint8_t (*layout)(const BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(layout);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	int32_t (*max_year)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(max_year);
	int32_t (*min_year)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(min_year);
	uint32_t (*rotated_offset)(const BaseStation *, TileIndexDiffC, const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(rotated_offset);
	void (*set_airport_psa)(BaseStation *, BasePersistentStorageArray *) noexcept OPENTTD_SERVICE_DEFAULT(set_airport_psa);
	const OpenTTDSharedServices *shared;
	uint16_t (*station_id)(const BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(station_id);
	const OpenTTDStorageServices *storage;
	const AirportTileSpec *(*tile_spec)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_spec);
	TTDPAirportType (*ttd_airport_type)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(ttd_airport_type);
	const OpenTTDVehicleServices *vehicles;
};
const OpenTTDAirportResolverServices &GetAirportResolverServices() noexcept;
extern "C" {
const OpenTTDAirportResolverServices *openttd_rust_airport_exchange(const OpenTTDAirportResolverServices *);
uint8_t openttd_rust_can_engine_use_station_abi(uint16_t, const Station *, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_can_engine_use_station(uint16_t a0, const Station *a1, const OpenTTDAirportResolverServices *a2) { return openttd_rust_can_engine_use_station_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_can_vehicle_use_station_abi(const OpenTTDVehicle *, const Station *, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_can_vehicle_use_station(const OpenTTDVehicle *a0, const Station *a1, const OpenTTDAirportResolverServices *a2) { return openttd_rust_can_vehicle_use_station_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_is_hangar_abi(uint32_t, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_is_hangar(uint32_t a0, const OpenTTDAirportResolverServices *a1) { return openttd_rust_is_hangar_abi(a0, a1) != 0; }
const AirportSpec *openttd_rust_airport_get_spec(uint32_t, uint8_t, const OpenTTDAirportResolverServices *);
const AirportSpec *openttd_rust_airport_spec(uint8_t, const OpenTTDAirportResolverServices *);
uint8_t openttd_rust_airport_available_abi(const AirportSpec *, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_airport_available(const AirportSpec *a0, const OpenTTDAirportResolverServices *a1) { return openttd_rust_airport_available_abi(a0, a1) != 0; }
uint8_t openttd_rust_airport_in_bounds_abi(const AirportSpec *, uint8_t, uint32_t, const OpenTTDAirportResolverServices *);
extern "C++" inline bool openttd_rust_airport_in_bounds(const AirportSpec *a0, uint8_t a1, uint32_t a2, const OpenTTDAirportResolverServices *a3) { return openttd_rust_airport_in_bounds_abi(a0, a1, a2, a3) != 0; }
void openttd_rust_animate_airport(uint32_t);
uint8_t openttd_rust_trigger_airport_tile_abi(Station *, uint32_t, uint8_t);
extern "C++" inline bool openttd_rust_trigger_airport_tile(Station *a0, uint32_t a1, uint8_t a2) { return openttd_rust_trigger_airport_tile_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_trigger_airport_abi(Station *, uint8_t, uint8_t);
extern "C++" inline bool openttd_rust_trigger_airport(Station *a0, uint8_t a1, uint8_t a2) { return openttd_rust_trigger_airport_abi(a0, a1, a2) != 0; }
void openttd_rust_airport_scope_new(OpenTTDAirportScopeResolver *, uint32_t, Station *, const AirportSpec *, uint8_t);
void openttd_rust_airport_resolver_object(OpenTTDResolverObject *, const OpenTTDAirportScopeResolver *);
TownScopeResolver *openttd_rust_airport_town(const OpenTTDAirportScopeResolver *, ResolverObject *);
ScopeResolver *openttd_rust_airport_scope(const OpenTTDAirportScopeResolver *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t);
void openttd_rust_storage_airport(const OpenTTDAirportScopeResolver *, const OpenTTDResolverObject *, uint32_t, int32_t);
uint32_t openttd_rust_airport_variable(const OpenTTDAirportScopeResolver *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_airport_random_bits(const OpenTTDAirportScopeResolver *);
void openttd_rust_airport_tile_scope_new(OpenTTDAirportTileScopeResolver *, const AirportTileSpec *, uint32_t, Station *);
void openttd_rust_airport_tile_resolver_object(OpenTTDResolverObject *, const OpenTTDAirportTileScopeResolver *, OpenTTDAirportScopeResolver *);
ScopeResolver *openttd_rust_airport_tile_scope(ScopeResolver *, ScopeResolver *, ScopeResolver *, uint8_t);
uint32_t openttd_rust_airport_tile_variable(const OpenTTDAirportTileScopeResolver *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_airport_tile_random_bits(const OpenTTDAirportTileScopeResolver *);
uint8_t openttd_rust_airport_translate_tile(uint8_t, const OpenTTDAirportResolverServices *);
}
#endif
