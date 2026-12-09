/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_resolver_ffi.h The Rust station scope record and the station table C++ fills. */
#ifndef RUST_STATION_RESOLVER_FFI_H
#define RUST_STATION_RESOLVER_FFI_H
#include "station_command_ffi.h"
#include "animation_ffi.h"
#include "cargo_storage_ffi.h"
#include "../cargo_type.h"
#include "../direction_type.h"
#include "../tile_type.h"
struct AirportSpec; struct Livery; enum TTDPAirportType : uint8_t;
struct ScopeResolver; struct TownScopeResolver; struct ResolverObject; struct SpriteGroup; struct Town;
struct OpenTTDResolverObject; struct OpenTTDSpriteGroupServices;
/* The scope record, defined once in Rust (`newgrf_station.rs`); the C++ StationScopeResolver
 * embeds it. Calls hold the game-state mutex. */
#include "abi-record-station_resolver.h"
struct OpenTTDStationResolverServices {
	TTDPAirportType (*airport_ttd_type)(const AirportSpec *) noexcept OPENTTD_SERVICE_DEFAULT(airport_ttd_type);
	int32_t (*build_date)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(build_date);
	uint64_t (*cached_cargo_triggers)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(cached_cargo_triggers);
	const OpenTTDCargoStorageServices *cargo;
	const OpenTTDCargoList *(*cargo_owner)(BaseStation *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(cargo_owner);
	uint16_t (*cargo_threshold)(const StationSpec *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_threshold);
	uint64_t (*cargo_triggers)(const StationSpec *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_triggers);
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	uint32_t (*company)(uint8_t, const Livery *) noexcept OPENTTD_SERVICE_DEFAULT(company);
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	uint8_t (*flags)(const StationSpec *) noexcept OPENTTD_SERVICE_DEFAULT(flags);
	const SpriteGroup *(*get_sprite_group)(const StationSpec *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(get_sprite_group);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	void (*set_random)(BaseStation *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_random);
	void (*set_waiting)(BaseStation *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_waiting);
	const OpenTTDSharedServices *shared;
	uint32_t (*speclist_grfid)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(speclist_grfid);
	uint16_t (*speclist_localidx)(const BaseStation *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(speclist_localidx);
	uint8_t (*spritegroups_cargo)(const StationSpec *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(spritegroups_cargo);
	size_t (*spritegroups_size)(const StationSpec *) noexcept OPENTTD_SERVICE_DEFAULT(spritegroups_size);
	uint16_t (*station_random)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(station_random);
	uint8_t (*tile_random)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(tile_random);
	uint8_t (*waiting)(BaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(waiting);
};
const OpenTTDStationResolverServices &GetStationResolverServices() noexcept;
extern "C" {
const OpenTTDStationResolverServices *openttd_rust_station_resolver_exchange(const OpenTTDStationResolverServices *);
void openttd_rust_station_scope_new(OpenTTDStationScopeResolver *, const StationSpec *, BaseStation *, uint32_t);
void openttd_rust_station_resolver_object(OpenTTDResolverObject *, OpenTTDStationScopeResolver *);
TownScopeResolver *openttd_rust_station_town_scope(const OpenTTDStationScopeResolver *, ResolverObject *);
ScopeResolver *openttd_rust_station_scope(const OpenTTDStationScopeResolver *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t);
uint32_t openttd_rust_station_variable(OpenTTDStationScopeResolver *, OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_station_random_bits(const OpenTTDStationScopeResolver *);
uint32_t openttd_rust_station_random_triggers(const OpenTTDStationScopeResolver *);
void openttd_rust_station_randomisation(BaseStation *, uint32_t, uint8_t, uint8_t);
uint16_t openttd_rust_station_callback(uint16_t, uint32_t, uint32_t, const StationSpec *, BaseStation *, uint32_t, int32_t *, size_t);
uint16_t openttd_rust_station_animation_callback(uint16_t, uint32_t, uint32_t, const StationSpec *, BaseStation *, uint32_t, int) noexcept;
void openttd_rust_station_slope_check(OpenTTDCommandCost *, uint32_t, uint32_t, const StationSpec *, uint8_t, uint8_t, uint8_t);
}
#endif
