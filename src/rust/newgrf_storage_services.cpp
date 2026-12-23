/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_storage_services.cpp Native storage pool operations. */
#include "../stdafx.h"
#include "../newgrf_storage.h"
#include "newgrf_storage_table.h"
#include "../safeguards.h"

const OpenTTDStorageServices &GetRustStorageServices() noexcept
{
	static const OpenTTDStorageServices services{
		.can_allocate_item = []() noexcept -> uint8_t { return PersistentStorage::CanAllocateItem(); },
		.delete_storage = [](PersistentStorage *storage) noexcept { delete storage; },
		.new_storage = [](uint32_t grfid, uint8_t feature, uint32_t tile) noexcept { return (new PersistentStorage(grfid, static_cast<GrfSpecFeature>(feature), TileIndex{tile}))->record; },
		.new_storage_at = [](uint32_t index) noexcept { return (new (PersistentStorageID(index)) PersistentStorage(0, GSF_INVALID, TileIndex{}))->record; },
		.pool = &_persistent_storage_pool.descriptor,
	};
	return services;
}
#include "service_table_check.hpp"
#include "abi-visit-OpenTTDStorageServices.hpp"
bool CheckAbi_storage() { return AbiServicesComplete(GetRustStorageServices()); }
