/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file house_resolver_ffi.h Stack contexts for house and shared-town resolution.
 * The game-state mutex pins these stack facades and their town and spec identities across
 * synchronous Action2 and storage reentry; no entry loads or resets the map or pools, or yields. */
#ifndef RUST_HOUSE_RESOLVER_FFI_H
#define RUST_HOUSE_RESOLVER_FFI_H
#include "abi-record-probe.h"
#include "town_ffi.h"
#include "house_ffi.h"
#include "newgrf_storage_ffi.h"
struct OpenTTDResolverObject;
struct ScopeResolver;
struct Station;
struct OpenTTDTownScope {
	Town *town;
	bool readonly;
};
struct OpenTTDHouseResolverServices;
const OpenTTDHouseResolverServices &GetHouseResolverServices() noexcept;
extern "C" {
OpenTTDTownScope openttd_rust_town_scope_new(Town *, bool);
}
#endif
