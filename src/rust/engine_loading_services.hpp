/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file engine_loading_services.hpp The engine pool's allocation and NewGRF file lookups for engine loading. */
#include "engine_loading_ffi.h"
#include "company_identity_ffi.h"
#include "engine_capabilities_ffi.h"
#include "engine_services.h"
#include "../engine_func.h"
#include "../newgrf_sound.h"
#include "../vehicle_func.h"

const OpenTTDEngineLoadingServices &GetRustEngineLoadingServices() noexcept
{
	static const OpenTTDEngineLoadingServices services{
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.identity = &GetRustCompanyIdentityServices(),
		.resolver = &GetRustVehicleResolverServices(),
		.shared = &GetRustSharedServices(),

		.engine_counts = _engine_counts,
		.engine_offsets = _engine_offsets,

		.can_allocate_item = []() noexcept { return Engine::CanAllocateItem(); },
		.clean_pool = []() noexcept { _engine_pool.CleanPool(); },
		.construct = [](VehicleType type, uint16_t internal_id) noexcept { return RustEngine(new Engine(type, internal_id)); },
		.construct_at = [](VehicleType type, uint16_t internal_id, uint16_t index) noexcept { new (EngineID{index}) Engine(type, internal_id); },
		.get_file_by_grfid = [](uint32_t grfid) noexcept { return GetFileByGRFID(grfid); },
		.get_new_grf_sound_id = [](const GRFFile *file, SoundID sound_id) noexcept { return GetNewGRFSoundID(file, sound_id); },
		.get_num_items = []() noexcept -> size_t { return Engine::GetNumItems(); },
		.get_pool_size = []() noexcept -> size_t { return Engine::GetPoolSize(); },
		.is_valid_image_index_aircraft = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_AIRCRAFT>(image_index); },
		.is_valid_image_index_road = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_ROAD>(image_index); },
		.is_valid_image_index_ship = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_SHIP>(image_index); },
		.is_valid_image_index_train = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_TRAIN>(image_index); },
		.order_sort = RustVehicleOrderSort,
		.reload_newgrf_data = []() noexcept { ReloadNewGRFData(); },
	};
	return services;
}
