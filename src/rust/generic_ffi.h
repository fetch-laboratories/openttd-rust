/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file generic_ffi.h Generic callback invocation and native Action2 facade.
 * Registration/reset run only during serialized GRF loading, outside evaluation.
 * Files/graphs outlive every invocation; no registry borrow spans evaluation or
 * playback. Nested calls have independent stack state. No ordinary-play leaf
 * throws; environmental failures terminate inside noexcept wrappers. */
#ifndef RUST_GENERIC_FFI_H
#define RUST_GENERIC_FFI_H
#include "services_ffi.h"
struct GRFFile;
struct SpriteGroup;
struct OpenTTDSpriteGroupServices;
struct OpenTTDGlobalVariableServices;
struct OpenTTDGenericResult { const GRFFile *file; uint16_t result; };
struct OpenTTDGenericServices {
	const OpenTTDSpriteGroupServices *common;
	const OpenTTDGlobalVariableServices *global;
	const OpenTTDSharedServices *shared;
};
const OpenTTDGenericServices &GetRustGenericServices() noexcept;
extern "C" {
void openttd_rust_generic_reset(const OpenTTDGenericServices *);
void openttd_rust_generic_add(uint8_t, const GRFFile *, const SpriteGroup *);
OpenTTDGenericResult openttd_rust_generic_ai(uint8_t, uint8_t, uint8_t, uint8_t, uint8_t, uint8_t, uint8_t, uint8_t, uint8_t);
}
#endif
