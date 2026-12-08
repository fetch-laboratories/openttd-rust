/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_spritegroup_ffi.h The Rust resolver record and the sprite-group table. */
#ifndef RUST_NEWGRF_SPRITEGROUP_FFI_H
#define RUST_NEWGRF_SPRITEGROUP_FFI_H
#include "service_defaults.hpp"
#include <array>
#include <cstddef>
#include <cstdint>
struct SpriteGroup;
struct ResolverObject;
struct ScopeResolver;
struct GRFFile;
struct NewGRFProfiler;
struct OpenTTDGlobalVariableServices;
struct DeterministicSpriteGroupAdjust;
struct DeterministicSpriteGroupRange;
struct DeterministicSpriteGroupResult;
enum CallbackID : uint16_t;
struct OpenTTDAirportResolverServices;
struct OpenTTDVehicleResolverServices;
struct OpenTTDIndustryResolverServices;
struct OpenTTDObjectServices;
struct OpenTTDStorageServices;
struct OpenTTDRoadStopResolverServices;
struct OpenTTDHouseResolverServices;
struct OpenTTDIndustryBuilder;

/** The class of a Rust scope value (Rust `ScopeClass`). */
enum class OpenTTDScopeClass : uint8_t {
	Base = 0, Vehicle = 1, Station = 2, Industries = 3, IndustryTile = 4, Object = 5, Town = 6,
	Airport = 7, Unported = 8, RoadStop = 9, House = 10, AirportTile = 11, Generic = 12,
};
/** The class of a Rust resolver record (Rust `ResolverClass`). */
enum class OpenTTDResolverClass : uint8_t {
	Base = 0, Vehicle = 1, Station = 2, Industries = 3, IndustryTile = 4, Unported = 5, RoadStop = 6,
	House = 7, Town = 8, Airport = 9, AirportTile = 10, Generic = 11, Object = 12, Cargo = 13,
};
/** A scope as a value: its class, its Rust state, and the C++ scope it stands for or null. */
struct OpenTTDScopeResolver {
	OpenTTDScopeClass class_;
	const void *data;
	ScopeResolver *native;
};
/** The class and scopes of a resolver record; an absent named scope holds `default_scope`. */
struct OpenTTDResolverScopes {
	OpenTTDResolverClass class_;
	OpenTTDScopeResolver self, parent, relative, default_scope;
	void *state;
};
/** The Rust `ResolverObject`: the original's members, the C++ object that embeds it, or
 * null for a record a Rust caller built, and its scopes. Calls hold the game-state mutex;
 * no Rust borrow of it spans a scope, procedure, storage or profiler call. */
struct OpenTTDResolverObject {
	CallbackID callback;
	uint32_t callback_param1, callback_param2, last_value, waiting_random_triggers, used_random_triggers;
	std::array<uint32_t, 3> reseed;
	const GRFFile *grffile;
	const SpriteGroup *root_spritegroup;
	ResolverObject *native;
	OpenTTDResolverScopes scopes;
};
struct OpenTTDResolverResult { const SpriteGroup *group; uint16_t callback; uint8_t kind; };
struct OpenTTDSpriteGroupServices {
	NewGRFProfiler *(*active_profiler)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(active_profiler);
	const DeterministicSpriteGroupAdjust *(*adjusts)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(adjusts);
	const OpenTTDAirportResolverServices *airport;
	void (*begin_resolve)(NewGRFProfiler *, OpenTTDResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(begin_resolve);
	uint8_t (*cmp_mode)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(cmp_mode);
	uint8_t (*count)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(count);
	const DeterministicSpriteGroupResult *(*default_result)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(default_result);
	uint8_t (*deterministic_var_scope)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_var_scope);
	void (*end_resolve)(NewGRFProfiler *, const OpenTTDResolverResult *) noexcept OPENTTD_SERVICE_DEFAULT(end_resolve);
	const SpriteGroup *(*error_group)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(error_group);
	const OpenTTDGlobalVariableServices *global;
	const SpriteGroup *const *(*groups)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(groups);
	const OpenTTDHouseResolverServices *house;
	const OpenTTDIndustryResolverServices *industry;
	OpenTTDIndustryBuilder *(*industry_builder)() noexcept OPENTTD_SERVICE_DEFAULT(industry_builder);
	uint8_t (*kind)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(kind);
	const SpriteGroup *const *(*loaded)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(loaded);
	const SpriteGroup *const *(*loading)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(loading);
	uint8_t (*lowest_randbit)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(lowest_randbit);
	OpenTTDResolverResult (*native)(const SpriteGroup *, OpenTTDResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(native);
	const OpenTTDObjectServices *object;
	uint8_t (*randomized_var_scope)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(randomized_var_scope);
	uint32_t (*random_bits)(const ScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(random_bits);
	uint32_t (*random_triggers)(const ScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(random_triggers);
	const DeterministicSpriteGroupRange *(*ranges)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(ranges);
	void (*recursive_resolve)(NewGRFProfiler *) noexcept OPENTTD_SERVICE_DEFAULT(recursive_resolve);
	void (*resolver_binding)(ResolverObject *, OpenTTDResolverScopes *) noexcept OPENTTD_SERVICE_DEFAULT(resolver_binding);
	uint16_t (*result)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(result);
	const OpenTTDRoadStopResolverServices *roadstop;
	ScopeResolver *(*scope)(ResolverObject *, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(scope);
	void (*scope_binding)(ScopeResolver *, OpenTTDScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(scope_binding);
	uint8_t (*size)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(size);
	const OpenTTDStorageServices *storage;
	void (*store_psa)(ScopeResolver *, uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(store_psa);
	uint8_t (*triggers)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(triggers);
	uint32_t (*variable)(const ScopeResolver *, uint8_t, uint32_t, bool *) noexcept OPENTTD_SERVICE_DEFAULT(variable);
	const OpenTTDVehicleResolverServices *vehicle;
};
const OpenTTDSpriteGroupServices &GetRustSpriteGroupServices() noexcept;
extern "C" {
uint32_t openttd_rust_resolver_reseed_sum(const OpenTTDResolverObject *);
uint32_t openttd_rust_scope_default_random();
uint32_t openttd_rust_scope_default_variable(uint8_t, bool *);
void openttd_rust_resolver_init(OpenTTDResolverObject *, ResolverObject *, const GRFFile *, CallbackID, uint32_t, uint32_t);
OpenTTDResolverResult openttd_rust_spritegroup_resolve(const OpenTTDSpriteGroupServices *, const SpriteGroup *, OpenTTDResolverObject *, bool);
OpenTTDResolverResult openttd_rust_resolver_resolve(const OpenTTDSpriteGroupServices *, OpenTTDResolverObject *);
uint16_t openttd_rust_resolver_callback(const OpenTTDSpriteGroupServices *, OpenTTDResolverObject *, int32_t *, size_t);
uint8_t openttd_rust_resolver_feature(const OpenTTDResolverObject *);
uint32_t openttd_rust_resolver_debug_id(const OpenTTDSpriteGroupServices *, const OpenTTDResolverObject *);
}
#endif
