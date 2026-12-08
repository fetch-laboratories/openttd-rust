/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file industry_resolver_ffi.h Stack contexts and typed native resolver leaves. */
#ifndef RUST_INDUSTRY_RESOLVER_FFI_H
#define RUST_INDUSTRY_RESOLVER_FFI_H
struct GRFFile;
#include "industry_ffi.h"
#include "newgrf_storage_ffi.h"
#include "../town_type.h"
enum class HouseZone : uint8_t;
struct ResolverObject;
struct OpenTTDResolverObject;
struct ScopeResolver;
struct TownScopeResolver;
struct Industry;
struct Town;
struct IndustrySpec;
struct IndustryTileSpec;
struct SpriteGroup;
struct OpenTTDSpriteGroupServices;
enum CallbackID : uint16_t;
/* The arguments of the two resolver objects' constructors, defined once in Rust
 * (`industry/resolver.rs`). */
#include "abi-record-industry_resolver.h"
struct OpenTTDIndustryResolverContext {
	OpenTTDIndustry *owner;
	Industry *industry;
	Town *town;
	uint32_t tile, random_bits;
	uint16_t id;
	uint8_t type;
};
/** Strict pool lookup consumes only canonical owner and native town association. */
struct OpenTTDIndustryResolverRef { OpenTTDIndustry *owner; Town *town; };
struct OpenTTDIndustryFounderInfo { uint8_t colours; bool is_ai; };
struct OpenTTDIndustryResolverServices {
	const OpenTTDSharedServices *shared;
	const OpenTTDIndustryLifecycleServices *lifecycle;
	const OpenTTDIndustryTileServices *tile;
	OpenTTDIndustryResolverRef (*get)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(get);
	uint16_t (*clean_gfx)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(clean_gfx);
	uint32_t (*nearby)(uint8_t, uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(nearby);
	uint32_t (*water_distance)(uint32_t, bool) noexcept OPENTTD_SERVICE_DEFAULT(water_distance);
	uint32_t (*town_tile)(const OpenTTDTownHandle *) noexcept OPENTTD_SERVICE_DEFAULT(town_tile);
	uint16_t (*town_id)(const OpenTTDTownHandle *) noexcept OPENTTD_SERVICE_DEFAULT(town_id);
	OpenTTDIndustryFounderInfo (*founder_info)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(founder_info);
	OpenTTDStorage256 *(*psa)(Industry *) noexcept OPENTTD_SERVICE_DEFAULT(psa);
	void (*set_psa)(Industry *, BasePersistentStorageArray *) noexcept OPENTTD_SERVICE_DEFAULT(set_psa);
	void (*unhandled)(uint8_t, bool, bool, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(unhandled);
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
	const OpenTTDTownHandle *(*town)(Industry *) noexcept OPENTTD_SERVICE_DEFAULT(town);
	void (*callback_error)(const IndustrySpec *, uint16_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(callback_error);
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
};
const OpenTTDIndustryResolverServices &GetIndustryResolverServices() noexcept;
extern "C" {
void openttd_rust_storage_industry(const OpenTTDIndustryResolverServices *, const OpenTTDStorageServices *, const OpenTTDIndustryResolverContext *, uint32_t, int32_t);
uint32_t openttd_rust_industry_variable(const OpenTTDIndustryResolverContext *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *, OpenTTDIndustryBuilder *, const OpenTTDIndustryResolverServices *);
uint32_t openttd_rust_industry_tile_variable(const OpenTTDIndustryResolverContext *, const OpenTTDResolverObject *, uint8_t, uint32_t, bool *, const OpenTTDIndustryResolverServices *);
uint32_t openttd_rust_industry_resolver_random(const OpenTTDIndustryResolverContext *);
uint32_t openttd_rust_industry_tile_random(const OpenTTDIndustryResolverContext *, const OpenTTDIndustryResolverServices *);
uint32_t openttd_rust_industry_tile_triggers(const OpenTTDIndustryResolverContext *, const OpenTTDIndustryResolverServices *);
void openttd_rust_industries_scope_new(OpenTTDIndustryResolverContext *, uint32_t, Industry *, uint8_t, uint32_t, const OpenTTDIndustryResolverServices *);
void openttd_rust_industry_tile_scope_new(OpenTTDIndustryResolverContext *, Industry *, uint32_t, const OpenTTDIndustryResolverServices *);
const GRFFile *openttd_rust_industry_grffile(uint8_t);
const GRFFile *openttd_rust_industry_tile_grffile(uint16_t);
void openttd_rust_industry_resolver_root(OpenTTDResolverObject *, Industry *, uint8_t, const OpenTTDIndustryResolverServices *);
void openttd_rust_industry_tile_root(OpenTTDResolverObject *, Industry *, uint16_t, const OpenTTDIndustryResolverServices *);
TownScopeResolver *openttd_rust_industry_resolver_town(const OpenTTDIndustryResolverContext *, ResolverObject *, const OpenTTDIndustryResolverServices *);
ScopeResolver *openttd_rust_industry_resolver_scope(const OpenTTDIndustryResolverContext *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t, const OpenTTDIndustryResolverServices *);
ScopeResolver *openttd_rust_industry_tile_scope(ScopeResolver *, ScopeResolver *, ScopeResolver *, uint8_t);
uint16_t openttd_rust_industry_callback(const OpenTTDIndustriesResolverArgs *, int32_t *, size_t, const OpenTTDIndustryResolverServices *);
uint16_t openttd_rust_industry_tile_callback(const OpenTTDIndustryTileResolverArgs *, int32_t *, size_t, const OpenTTDIndustryResolverServices *);
uint16_t openttd_rust_industry_tile_animation_callback(uint16_t, uint32_t, uint32_t, const IndustryTileSpec *, Industry *, uint32_t, int) noexcept;
uint32_t openttd_rust_industry_probability(uint8_t, uint8_t, uint32_t, const OpenTTDIndustryResolverServices *);
uint8_t openttd_rust_industry_refuses_abi(Industry *, OpenTTDIndustry *, uint8_t, const OpenTTDIndustryResolverServices *);
extern "C++" inline bool openttd_rust_industry_refuses(Industry *a0, OpenTTDIndustry *a1, uint8_t a2, const OpenTTDIndustryResolverServices *a3) { return openttd_rust_industry_refuses_abi(a0, a1, a2, a3) != 0; }
}
#endif
