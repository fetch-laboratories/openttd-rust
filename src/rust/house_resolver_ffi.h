/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file house_resolver_ffi.h Stack contexts for house and shared-town resolution.
 * The game-state mutex pins these stack facades and their town and spec identities across
 * synchronous Action2 and storage reentry; no entry loads or resets the map or pools, or yields. */
#ifndef RUST_HOUSE_RESOLVER_FFI_H
#define RUST_HOUSE_RESOLVER_FFI_H
#include "spec_services_ffi.h"
#include "town_ffi.h"
#include "house_ffi.h"
#include "newgrf_storage_ffi.h"
struct OpenTTDTownCommandServices;
struct OpenTTDResolverObject;
struct OpenTTDSpriteGroupServices;
struct ScopeResolver;
struct HouseSpec;
struct GRFFile;
struct Station;
struct OpenTTDTownScope {
	Town *town;
	OpenTTDTownState *owner;
	uint16_t id;
	bool readonly;
};
struct OpenTTDHouseScope {
	OpenTTDTownScope town;
	uint64_t watched_cargo_triggers;
	uint32_t tile;
	int32_t view;
	uint16_t house_id;
	uint8_t initial_random_bits;
	bool not_yet_constructed;
};
struct OpenTTDHouseSearchSpec { uint32_t grfid; uint16_t local, house_class; bool has_file; };
struct OpenTTDHouseFileIdentity { uint32_t grfid; bool has_file; };
struct OpenTTDHouseNearbySpec { const GRFFile *file; uint16_t local, house_class; };
struct OpenTTDHouseCallbackArgs {
	Town *town;
	uint64_t watched_cargo_triggers;
	uint32_t param1, param2, tile;
	int32_t view;
	uint16_t house_id, callback;
	uint8_t initial_random_bits;
	bool not_yet_constructed;
};
struct OpenTTDHouseResolverServices {
	const OpenTTDTownLeaves *towns;
	const OpenTTDSharedServices *shared;
	const OpenTTDStorageServices *storage;
	const OpenTTDTownCommandServices *commands;
	uint8_t (*larger_towns)() noexcept OPENTTD_SERVICE_DEFAULT(larger_towns);
	uint8_t (*stage)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(stage);
	int32_t (*age)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(age);
	uint8_t (*random_bits)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(random_bits);
	uint8_t (*random_triggers)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(random_triggers);
	OpenTTDHouseSearchSpec (*search_spec)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(search_spec);
	OpenTTDHouseNearbySpec (*nearby_spec)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(nearby_spec);
	OpenTTDHouseFileIdentity (*file_identity)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(file_identity);
	OpenTTDBadgeSpan (*badges)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(badges);
	uint16_t (*spec_house)(const HouseSpec *) noexcept OPENTTD_SERVICE_DEFAULT(spec_house);
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	const HouseSpec *(*get)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(get);
};
const OpenTTDHouseResolverServices &GetHouseResolverServices() noexcept;
extern "C" {
const OpenTTDHouseResolverServices *openttd_rust_house_resolver_exchange(const OpenTTDHouseResolverServices *);
uint16_t openttd_rust_house_animation_callback(uint16_t, uint32_t, uint32_t, const HouseSpec *, Town *, uint32_t, uint64_t) noexcept;
uint16_t openttd_rust_house_callback(const OpenTTDHouseCallbackArgs *, int32_t *, size_t);
const GRFFile *openttd_rust_house_spec_grf(uint16_t);
OpenTTDHouseScope openttd_rust_house_scope_new(uint16_t, uint32_t, Town *, bool, uint8_t, uint64_t, int32_t);
OpenTTDTownScope openttd_rust_town_scope_new(Town *, bool);
void openttd_rust_house_resolver_object(OpenTTDResolverObject *, uint16_t, uint32_t, bool);
uint32_t openttd_rust_house_debug_id(const OpenTTDHouseScope *);
ScopeResolver *openttd_rust_house_scope(ScopeResolver *, ScopeResolver *, ScopeResolver *, uint8_t);
ScopeResolver *openttd_rust_town_scope(ScopeResolver *, ScopeResolver *, uint8_t);
void openttd_rust_house_classes_reset();
uint16_t openttd_rust_house_class_allocate(uint8_t, uint32_t);
uint32_t openttd_rust_house_variable(const OpenTTDHouseResolverServices *, const OpenTTDHouseScope *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_house_random_bits(const OpenTTDHouseResolverServices *, const OpenTTDHouseScope *);
uint32_t openttd_rust_house_random_triggers(const OpenTTDHouseResolverServices *, const OpenTTDHouseScope *);
uint32_t openttd_rust_town_variable(const OpenTTDHouseResolverServices *, const OpenTTDTownScope *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
void openttd_rust_town_scope_store(const OpenTTDHouseResolverServices *, const OpenTTDTownScope *, const OpenTTDResolverObject *, uint32_t, int32_t);
}
#endif
