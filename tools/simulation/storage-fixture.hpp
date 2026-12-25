/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * The NewGRF storages a fixture reads, writes and makes outside the pool, in both roles. The
 * candidate's are Rust records (newgrf_storage.rs) with no member functions; both roles get one
 * name for each operation the consoles use.
 */
#ifndef STORAGE_FIXTURE_HPP
#define STORAGE_FIXTURE_HPP
#include "newgrf_storage.h"
#ifdef WITH_RUST
#include "rust/newgrf_storage_ffi.h"
inline int32_t FixtureStorageValue(const PersistentStorage *psa, uint pos) { return pos < psa->storage.size() ? psa->storage[pos] : 0; }
inline void FixtureStoreValue(PersistentStorage *psa, uint pos, int32_t value) { openttd_rust_storage_store(psa, pos, value); }
/** A storage that generation, which cleans the pools, leaves alone. */
struct FixtureFreeStorage {
	PersistentStorage *const storage = openttd_rust_storage_new();
	FixtureFreeStorage() = default;
	FixtureFreeStorage(const FixtureFreeStorage &) = delete;
	~FixtureFreeStorage() { openttd_rust_storage_delete(this->storage); }
	int32_t GetValue(uint pos) const { return FixtureStorageValue(this->storage, pos); }
	void StoreValue(uint pos, int32_t value) { FixtureStoreValue(this->storage, pos, value); }
};
#else
inline int32_t FixtureStorageValue(const PersistentStorage *psa, uint pos) { return psa->GetValue(pos); }
inline void FixtureStoreValue(PersistentStorage *psa, uint pos, int32_t value) { psa->StoreValue(pos, value); }
using FixtureFreeStorage = PersistentStorageArray<int32_t, 16>;
#endif
#endif /* STORAGE_FIXTURE_HPP */
