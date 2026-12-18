/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_spritegroup_table.h The sprite-group table: the group-member leaves, the profiler,
 * the bindings of a C++-built object, the unported classes' virtuals and the features' tables. */
#ifndef RUST_NEWGRF_SPRITEGROUP_TABLE_H
#define RUST_NEWGRF_SPRITEGROUP_TABLE_H
#include "newgrf_spritegroup_ffi.h"
struct NewGRFProfiler;
struct OpenTTDGlobalVariableServices;
struct DeterministicSpriteGroupAdjust;
struct DeterministicSpriteGroupRange;
struct DeterministicSpriteGroupResult;
struct OpenTTDAirportResolverServices;
struct OpenTTDVehicleResolverServices;
struct OpenTTDIndustryResolverServices;
struct OpenTTDObjectServices;
struct OpenTTDStorageServices;
struct OpenTTDHouseResolverServices;
struct OpenTTDIndustryBuilder;
struct OpenTTDSpriteGroupServices {
	NewGRFProfiler *(*active_profiler)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(active_profiler);
	const uint16_t *(*add_output)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(add_output);
	const DeterministicSpriteGroupAdjust *(*adjusts)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(adjusts);
	const uint8_t *(*again)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(again);
	const OpenTTDAirportResolverServices *airport;
	void (*begin_resolve)(NewGRFProfiler *, OpenTTDResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(begin_resolve);
	const uint8_t *(*cargo_input)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_input);
	const uint8_t *(*cargo_output)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_output);
	uint8_t (*cmp_mode)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(cmp_mode);
	uint8_t (*count)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(count);
	const DeterministicSpriteGroupResult *(*default_result)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(default_result);
	uint8_t (*deterministic_var_scope)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(deterministic_var_scope);
	int32_t (*divide)(int32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(divide);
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
	const uint8_t *(*num_input)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(num_input);
	const uint8_t *(*num_output)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(num_output);
	uint8_t (*num_sprites)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(num_sprites);
	const OpenTTDObjectServices *object;
	uint8_t (*randomized_var_scope)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(randomized_var_scope);
	uint32_t (*random_bits)(const ScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(random_bits);
	uint32_t (*random_triggers)(const ScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(random_triggers);
	const DeterministicSpriteGroupRange *(*ranges)(const SpriteGroup *, size_t *) noexcept OPENTTD_SERVICE_DEFAULT(ranges);
	void (*recursive_resolve)(NewGRFProfiler *) noexcept OPENTTD_SERVICE_DEFAULT(recursive_resolve);
	int32_t (*remainder)(int32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(remainder);
	void (*resolver_binding)(ResolverObject *, OpenTTDResolverScopes *) noexcept OPENTTD_SERVICE_DEFAULT(resolver_binding);
	uint16_t (*result)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(result);
	ScopeResolver *(*scope)(ResolverObject *, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(scope);
	void (*scope_binding)(ScopeResolver *, OpenTTDScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(scope_binding);
	uint8_t (*size)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(size);
	uint32_t (*sprite)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(sprite);
	const OpenTTDStorageServices *storage;
	void (*store_psa)(ScopeResolver *, uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(store_psa);
	const int16_t *(*subtract_input)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(subtract_input);
	uint8_t (*triggers)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(triggers);
	uint32_t (*variable)(const ScopeResolver *, uint8_t, uint32_t, bool *) noexcept OPENTTD_SERVICE_DEFAULT(variable);
	const OpenTTDVehicleResolverServices *vehicle;
	const uint8_t *(*version)(const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(version);
};
#endif
