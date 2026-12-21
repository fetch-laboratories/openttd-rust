/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_storage_ffi.h Serialized canonical NewGRF storage owner. */
#ifndef RUST_NEWGRF_STORAGE_FFI_H
#define RUST_NEWGRF_STORAGE_FFI_H
#include <cstdint>
#include "abi-record-newgrf_storage.h"
struct PersistentStorage;
struct OpenTTDStorage16;
struct OpenTTDStorageServices;
/** All entries hold the native game-state mutex (including generation/main).
 * Records stay allocated until their owner's destruction. Save/load calls
 * return before SlObject/SlError; no Rust frame spans native file errors. */
const OpenTTDStorageServices &GetRustStorageServices() noexcept;
extern "C" {
OpenTTDStorage16 *openttd_rust_storage16_new(void *);
void openttd_rust_storage16_delete(OpenTTDStorage16 *);
int32_t *openttd_rust_storage16_data(OpenTTDStorage16 *);
void openttd_rust_storage16_store(OpenTTDStorage16 *, uint32_t, int32_t);
int32_t openttd_rust_storage16_get(const OpenTTDStorage16 *, uint32_t);
OpenTTDPersistentStorage *openttd_rust_storage256_new(PersistentStorage *, uint32_t, uint8_t, uint32_t);
void openttd_rust_storage256_delete(OpenTTDPersistentStorage *);
void openttd_rust_storage256_store(OpenTTDPersistentStorage *, uint32_t, int32_t);
int32_t openttd_rust_storage256_get(const OpenTTDPersistentStorage *, uint32_t);
void openttd_rust_storage_switch_mode(uint8_t, bool);
void openttd_rust_storage_temp_store(uint32_t, int32_t);
int32_t openttd_rust_storage_temp_get(uint32_t);
}
#endif /* RUST_NEWGRF_STORAGE_FFI_H */
