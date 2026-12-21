/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_spritegroup_table.h The sprite-group table: the group-member leaves, the profiler,
 * the bindings of a C++-built object, the unported classes' virtuals and the features' tables. */
#ifndef RUST_NEWGRF_SPRITEGROUP_TABLE_H
#define RUST_NEWGRF_SPRITEGROUP_TABLE_H
#include "newgrf_spritegroup_ffi.h"
struct NewGRFProfiler;
struct OpenTTDGlobalVariableServices;
struct OpenTTDAirportResolverServices;
struct OpenTTDVehicleResolverServices;
struct OpenTTDIndustryResolverServices;
struct OpenTTDObjectServices;
struct OpenTTDStorageServices;
struct OpenTTDHouseResolverServices;
struct OpenTTDIndustryBuilder;
struct OpenTTDSpriteGroupServices {
	NewGRFProfiler *(*active_profiler)(const GRFFile *) noexcept OPENTTD_SERVICE_DEFAULT(active_profiler);
	const OpenTTDAirportResolverServices *airport;
	void (*begin_resolve)(NewGRFProfiler *, OpenTTDResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(begin_resolve);
	int32_t (*divide)(int32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(divide);
	void (*end_resolve)(NewGRFProfiler *, const OpenTTDResolverResult *) noexcept OPENTTD_SERVICE_DEFAULT(end_resolve);
	const OpenTTDGlobalVariableServices *global;
	const OpenTTDHouseResolverServices *house;
	const OpenTTDIndustryResolverServices *industry;
	OpenTTDIndustryBuilder *(*industry_builder)() noexcept OPENTTD_SERVICE_DEFAULT(industry_builder);
	OpenTTDResolverResult (*native)(const SpriteGroup *, OpenTTDResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(native);
	const OpenTTDObjectServices *object;
	uint32_t (*random_bits)(const ScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(random_bits);
	uint32_t (*random_triggers)(const ScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(random_triggers);
	void (*recursive_resolve)(NewGRFProfiler *) noexcept OPENTTD_SERVICE_DEFAULT(recursive_resolve);
	int32_t (*remainder)(int32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(remainder);
	void (*resolver_binding)(ResolverObject *, OpenTTDResolverScopes *) noexcept OPENTTD_SERVICE_DEFAULT(resolver_binding);
	ScopeResolver *(*scope)(ResolverObject *, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(scope);
	void (*scope_binding)(ScopeResolver *, OpenTTDScopeResolver *) noexcept OPENTTD_SERVICE_DEFAULT(scope_binding);
	const OpenTTDStorageServices *storage;
	void (*store_psa)(ScopeResolver *, uint32_t, int32_t) noexcept OPENTTD_SERVICE_DEFAULT(store_psa);
	uint32_t (*variable)(const ScopeResolver *, uint8_t, uint32_t, bool *) noexcept OPENTTD_SERVICE_DEFAULT(variable);
	const OpenTTDVehicleResolverServices *vehicle;
};
#endif
