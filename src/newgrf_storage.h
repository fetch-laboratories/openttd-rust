/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_storage.h Functionality related to the temporary and persistent storage arrays for NewGRFs. */

#ifndef NEWGRF_STORAGE_H
#define NEWGRF_STORAGE_H

#include "core/pool_type.hpp"
#include "rust/pool.hpp"
#include "newgrf.h"
#include "tile_type.h"
#include "rust/newgrf_storage_ffi.h"

/**
 * Mode switches to the behaviour of persistent storage array.
 */
enum PersistentStorageMode : uint8_t {
	PSM_ENTER_GAMELOOP,   ///< Enter the gameloop, changes will be permanent.
	PSM_LEAVE_GAMELOOP,   ///< Leave the gameloop, changes will be temporary.
	PSM_ENTER_COMMAND,    ///< Enter command scope, changes will be permanent.
	PSM_LEAVE_COMMAND,    ///< Leave command scope, revert to previous mode.
	PSM_ENTER_TESTMODE,   ///< Enter command test mode, changes will be temporary.
	PSM_LEAVE_TESTMODE,   ///< Leave command test mode, revert to previous mode.
};

/**
 * Base class for all persistent NewGRF storage arrays. Nothing fancy, only here
 * so we have a generalised access to the mode switch. The members live in the Rust record.
 */
struct BasePersistentStorageArray {
	static void SwitchMode(PersistentStorageMode mode, bool ignore_prev_mode = false);
};

/**
 * Class for persistent storage of data.
 * On #ClearChanges that data is either reverted or saved.
 * @tparam TYPE the type of variable to store.
 * @tparam SIZE the size of the array.
 */
template <typename TYPE, uint SIZE>
struct PersistentStorageArray : BasePersistentStorageArray {
	using StorageType = std::array<TYPE, SIZE>;

	static_assert(std::is_same_v<TYPE, int32_t> && SIZE == 16);
	OpenTTDStorage16 *rust_storage = openttd_rust_storage16_new(this);
	StorageType &storage = *reinterpret_cast<StorageType *>(openttd_rust_storage16_data(this->rust_storage)); ///< Canonical save alias.

	PersistentStorageArray() = default;
	PersistentStorageArray(const PersistentStorageArray &) = delete;
	PersistentStorageArray &operator=(const PersistentStorageArray &) = delete;
	~PersistentStorageArray() { openttd_rust_storage16_delete(this->rust_storage); }
	void StoreValue(uint pos, int32_t value) { openttd_rust_storage16_store(this->rust_storage, pos, value); }
	TYPE GetValue(uint pos) const { return openttd_rust_storage16_get(this->rust_storage, pos); }
};


typedef PersistentStorageArray<int32_t, 16> OldPersistentStorage;

using PersistentStorageID = PoolID<uint32_t, struct PersistentStorageIDTag, 0xFF000, 0xFFFFF>;

struct PersistentStorage;
using PersistentStoragePool = RustPool<PersistentStorage, PersistentStorageID, 1>;

extern PersistentStoragePool _persistent_storage_pool;

/**
 * Class for pooled persistent storage of data. Its record, with the members and the values,
 * is Rust's; the pool binds it to the slot.
 */
struct PersistentStorage : PersistentStoragePool::PoolItem<&_persistent_storage_pool> {
	OpenTTDPersistentStorage *const record; ///< The Rust record, which this item owns.

	/** We don't want GCC to zero our struct! It already is zeroed and has an index! */
	PersistentStorage(const uint32_t new_grfid, GrfSpecFeature feature, TileIndex tile) : record(openttd_rust_storage256_new(this, new_grfid, feature, tile.base()))
	{
		_persistent_storage_pool.BindRecord(this->index.base(), this, this->record);
	}
	PersistentStorage(const PersistentStorage &) = delete;
	PersistentStorage &operator=(const PersistentStorage &) = delete;
	~PersistentStorage()
	{
		_persistent_storage_pool.RetireRecord(this->index.base(), this, this->record);
		openttd_rust_storage256_delete(this->record);
	}

	/** The record, whose members and values C++ reads in place. */
	OpenTTDPersistentStorage &Record() const { return *this->record; }
	void StoreValue(uint pos, int32_t value) { openttd_rust_storage256_store(this->record, pos, value); }
	int32_t GetValue(uint pos) const { return openttd_rust_storage256_get(this->record, pos); }
};

static_assert(std::tuple_size_v<OldPersistentStorage::StorageType> <= std::size(decltype(OpenTTDPersistentStorage::storage){}));

#endif /* NEWGRF_STORAGE_H */
