/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_spritegroup_ffi.h The Rust resolver record and the sprite-group entries. */
#ifndef RUST_NEWGRF_SPRITEGROUP_FFI_H
#define RUST_NEWGRF_SPRITEGROUP_FFI_H
#include "service_defaults.hpp"
#include <array>
#include <cstddef>
#include <cstdint>
/** The kind of a sprite group: the fork's replacement for the original's virtual table (Rust `SpriteGroupKind`). */
enum class SpriteGroupKind : uint8_t { Real, Deterministic, Randomized, Callback, Result, Layout, Production, Native };
/* The common header of every sprite group, defined once in Rust (`newgrf_spritegroup.rs`). */
#include "abi-record-sprite_group_header.h"
struct ResolverObject;
struct ScopeResolver;
struct GRFFile;
enum CallbackID : uint16_t;

/** The class of a Rust scope value (Rust `ScopeClass`). */
enum class OpenTTDScopeClass : uint8_t {
	Base = 0, Vehicle = 1, Station = 2, Industries = 3, IndustryTile = 4, Object = 5, Town = 6,
	Airport = 7, Unported = 8, RoadStop = 9, House = 10, AirportTile = 11, Generic = 12, Badge = 13,
};
/** The class of a Rust resolver record (Rust `ResolverClass`). */
enum class OpenTTDResolverClass : uint8_t {
	Base = 0, Vehicle = 1, Station = 2, Industries = 3, IndustryTile = 4, Unported = 5, RoadStop = 6,
	House = 7, Town = 8, Airport = 9, AirportTile = 10, Generic = 11, Object = 12, Cargo = 13, Badge = 14,
};
/* The resolver record and its scopes, defined once in Rust (`newgrf_spritegroup.rs`). Calls
 * hold the game-state mutex; no Rust borrow of a record spans a scope, procedure, storage or
 * profiler call. */
#include "abi-record-spritegroup.h"
struct OpenTTDResolverResult { const SpriteGroup *group; uint16_t callback; uint8_t kind; };
struct OpenTTDSpriteGroupServices;
const OpenTTDSpriteGroupServices &GetRustSpriteGroupServices() noexcept;
extern "C" {
uint32_t openttd_rust_resolver_reseed_sum(const OpenTTDResolverObject *);
uint32_t openttd_rust_scope_default_random();
uint32_t openttd_rust_scope_default_variable(uint8_t, bool *);
void openttd_rust_resolver_init(OpenTTDResolverObject *, ResolverObject *, const GRFFile *, CallbackID, uint32_t, uint32_t);
OpenTTDResolverResult openttd_rust_spritegroup_resolve(const OpenTTDSpriteGroupServices *, const SpriteGroup *, OpenTTDResolverObject *, bool);
OpenTTDResolverResult openttd_rust_resolver_resolve(const OpenTTDSpriteGroupServices *, OpenTTDResolverObject *);
uint16_t openttd_rust_resolver_callback(const OpenTTDSpriteGroupServices *, OpenTTDResolverObject *, int32_t *, size_t);
uint8_t openttd_rust_resolver_feature(const OpenTTDSpriteGroupServices *, const OpenTTDResolverObject *);
uint32_t openttd_rust_resolver_debug_id(const OpenTTDSpriteGroupServices *, const OpenTTDResolverObject *);
void openttd_rust_spritegroup_pool_clean();
}
#endif
