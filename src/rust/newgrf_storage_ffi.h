/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_storage_ffi.h The NewGRF storages of Rust. Every entry holds the native game-state mutex. */
#ifndef RUST_NEWGRF_STORAGE_FFI_H
#define RUST_NEWGRF_STORAGE_FFI_H
#include <cstdint>
struct PersistentStorage;
struct RustPoolCore;
extern "C" {
RustPoolCore *openttd_rust_persistent_storage_pool();
void openttd_rust_storage_switch_mode(uint8_t, bool);
void openttd_rust_storage_temp_store(uint32_t, int32_t);
int32_t openttd_rust_storage_temp_get(uint32_t);
/* For the native fixtures: a storage outside the pool, and StoreValue. */
PersistentStorage *openttd_rust_storage_new();
void openttd_rust_storage_delete(PersistentStorage *);
void openttd_rust_storage_store(PersistentStorage *, uint32_t, int32_t);
}
#endif /* RUST_NEWGRF_STORAGE_FFI_H */
