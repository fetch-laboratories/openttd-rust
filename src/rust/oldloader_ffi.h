/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file oldloader_ffi.h The Rust reader of TTO, TTD and TTDPatch savegames. */
#ifndef RUST_OLDLOADER_FFI_H
#define RUST_OLDLOADER_FFI_H
#include <stddef.h>
#include <stdint.h>
#include "call_ffi.h"

struct OpenTTDOldLoaderServices;

extern "C" {
/* LoadOldSaveGame after the facade opened the file (null when it did not): the StringID the facade passes to SetSaveLoadError, STR_NULL when the game loaded. */
uint32_t OPENTTD_RUST_CALL openttd_rust_oldloader_load(const OpenTTDOldLoaderServices *services, void *file, const char *name, size_t name_length);
/* GetOldSaveGameName on the open file: sink(target, ...) receives the name. */
void OPENTTD_RUST_CALL openttd_rust_oldloader_save_game_name(void *file, void (OPENTTD_RUST_CALL *sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
}

#endif /* RUST_OLDLOADER_FFI_H */
