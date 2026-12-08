/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file object_resolver_ffi.h The object scope record and the resolver exports.
 * Game-state serialization pins object/spec/town shells for synchronous Action2
 * and storage reentry: no reset, load or yield occurs. No scope borrow crosses
 * evaluation or a native leaf. Leaves are noexcept; panics/environmental failures
 * terminate. Generation cancellation and save/load frames remain native. */
#ifndef RUST_OBJECT_RESOLVER_FFI_H
#define RUST_OBJECT_RESOLVER_FFI_H
#include "service_defaults.hpp"
#include <cstdint>
#include <cstddef>
struct Object;
struct ObjectSpec;
struct Town;
struct ScopeResolver;
struct TownScopeResolver;
struct ResolverObject;
struct OpenTTDResolverObject;
struct OpenTTDSpriteGroupServices;
struct OpenTTDObjectServices;
struct OpenTTDObjectResolverArgs;
/* `ObjectScopeResolver`'s members, defined once in Rust (`objects.rs`). */
#include "abi-record-object_scope.h"
struct OpenTTDObjectResolverServices {
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	TownScopeResolver *(*existing_town)(ResolverObject *) noexcept OPENTTD_SERVICE_DEFAULT(existing_town);
	TownScopeResolver *(*make_town)(ResolverObject *, Town *, bool) noexcept OPENTTD_SERVICE_DEFAULT(make_town);
};
const OpenTTDObjectServices &GetRustObjectServices() noexcept;
const OpenTTDObjectResolverServices &GetObjectResolverServices() noexcept;
void InstallRustObjectServices();
extern "C" {
const OpenTTDObjectServices *openttd_rust_object_services_exchange(const OpenTTDObjectServices *);
void openttd_rust_object_scope_init(OpenTTDObjectScope *, Object *, const ObjectSpec *, uint32_t, uint8_t);
void openttd_rust_object_resolver_object(OpenTTDResolverObject *, const ObjectSpec *, Object *);
uint32_t openttd_rust_object_debug_id(const OpenTTDObjectScope *);
uint32_t openttd_rust_object_random_bits(const OpenTTDObjectScope *);
uint32_t openttd_rust_object_variable(const OpenTTDResolverObject *, const OpenTTDObjectScope *, uint8_t, uint32_t, bool *);
ScopeResolver *openttd_rust_object_scope(const OpenTTDObjectScope *, ResolverObject *, ScopeResolver *, ScopeResolver *, uint8_t);
uint16_t openttd_rust_object_callback(const OpenTTDObjectResolverArgs *, int32_t *, size_t);
uint16_t openttd_rust_object_animation_callback(uint16_t, uint32_t, uint32_t, const ObjectSpec *, Object *, uint32_t, int32_t) noexcept;
uint8_t openttd_rust_object_enabled_abi(const OpenTTDObjectServices *, const ObjectSpec *);
extern "C++" inline bool openttd_rust_object_enabled(const OpenTTDObjectServices *a0, const ObjectSpec *a1) { return openttd_rust_object_enabled_abi(a0, a1) != 0; }
uint8_t openttd_rust_object_ever_available_abi(const OpenTTDObjectServices *, const ObjectSpec *);
extern "C++" inline bool openttd_rust_object_ever_available(const OpenTTDObjectServices *a0, const ObjectSpec *a1) { return openttd_rust_object_ever_available_abi(a0, a1) != 0; }
uint8_t openttd_rust_object_was_available_abi(const OpenTTDObjectServices *, const ObjectSpec *);
extern "C++" inline bool openttd_rust_object_was_available(const OpenTTDObjectServices *a0, const ObjectSpec *a1) { return openttd_rust_object_was_available_abi(a0, a1) != 0; }
uint8_t openttd_rust_object_available_abi(const OpenTTDObjectServices *, const ObjectSpec *);
extern "C++" inline bool openttd_rust_object_available(const OpenTTDObjectServices *a0, const ObjectSpec *a1) { return openttd_rust_object_available_abi(a0, a1) != 0; }
}
#endif
