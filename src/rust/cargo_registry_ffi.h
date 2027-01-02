/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file cargo_registry_ffi.h Canonical cargo registry and synchronous invocation boundary.
 * Loading/reset is serialized outside callbacks. Native specs/files outlive calls;
 * spans alias Rust buffers until the next rebuild. No borrow spans Action2 reentry.
 * Parser and save/load exception frames stay native; noexcept leaves terminate on
 * environmental failures. Rust panics abort. */
#ifndef RUST_CARGO_REGISTRY_FFI_H
#define RUST_CARGO_REGISTRY_FFI_H
#include "services_ffi.h"
#include "cargo_registry_lookup.h"
struct CargoSpec;
struct GRFFile;
struct SpriteGroup;
struct OpenTTDCargoSpec;
struct OpenTTDCargoSpecLists;
extern "C" {
uint64_t *openttd_rust_cargo_mask();
OpenTTDCargoSpec *openttd_rust_cargo_specs();
OpenTTDCargoSpecLists *openttd_rust_cargo_spec_lists();
}
#endif
