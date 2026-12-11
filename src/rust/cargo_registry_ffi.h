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
struct OpenTTDSpriteGroupServices;
struct OpenTTDCargoRegistryServices;
const OpenTTDCargoRegistryServices &GetRustCargoRegistryServices() noexcept;
extern "C" {
uint64_t *openttd_rust_cargo_mask();
uint64_t *openttd_rust_standard_cargo_mask();
uint8_t *openttd_rust_cargo_reverse();
void openttd_rust_cargo_setup(const OpenTTDCargoRegistryServices *, uint8_t);
void openttd_rust_cargo_labels_rebuild();
void openttd_rust_cargo_bitnum_changed(const CargoSpec *, uint8_t, const GRFFile *);
uint8_t openttd_rust_cargo_is_default_abi(uint8_t);
extern "C++" inline bool openttd_rust_cargo_is_default(uint8_t a0) { return openttd_rust_cargo_is_default_abi(a0) != 0; }
OpenTTDCargoLabels openttd_rust_cargo_climate_labels();
void openttd_rust_cargo_sort(const OpenTTDCargoRegistryServices *);
void openttd_rust_cargo_finalise();
uint8_t openttd_rust_cargo_translate(uint8_t, const GRFFile *, bool);
void openttd_rust_cargo_build_inverse(const GRFFile *);
void openttd_rust_cargo_fallback(const GRFFile *, uint32_t, uint32_t, uint32_t);
uint32_t openttd_rust_cargo_custom_sprite(const CargoSpec *);
uint16_t openttd_rust_cargo_callback(uint16_t, uint32_t, uint32_t, const CargoSpec *, int32_t *, size_t);
}
#endif
