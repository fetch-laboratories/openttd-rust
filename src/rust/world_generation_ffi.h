/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file world_generation_ffi.h Complete world-generation lifecycle boundary. */
#ifndef RUST_WORLD_GENERATION_FFI_H
#define RUST_WORLD_GENERATION_FFI_H
#include "landscape_generation_ffi.h"
#include "town_founding_ffi.h"
#include "industry_ffi.h"
#include "object_ffi.h"
#include "engine_ffi.h"
#include "clock_ffi.h"
struct OpenTTDWorldFrame;
struct ScriptUnwind;
struct OpenTTDSessionServices;
struct OpenTTDSessionFrame;
struct OpenTTDWorldObject { OpenTTDCommandCost *out, *tmp, *aux; };
/* All calls are serialized by the game-state mutex. Progress may yield; no map
 * descriptor or owner borrow spans it. Ordinary native exceptions stay in the
 * call-local frame; Rust returns before a non-abort exception is rethrown. */
struct OpenTTDWorldServices;
#include "abi-table-genworld.h"
const OpenTTDWorldServices &GetRustWorldServices() noexcept;
extern "C" {
uint8_t openttd_rust_generate_world_abi(const OpenTTDSessionServices *, OpenTTDSessionFrame *, GenWorldMode, uint32_t, uint32_t, bool, GWDoneProc *const *);
}
#endif /* RUST_WORLD_GENERATION_FFI_H */
