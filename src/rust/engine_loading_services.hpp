/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file engine_loading_services.hpp The engine pool's allocation and NewGRF file lookups for engine loading. */
#include "engine_loading_ffi.h"
#include "company_identity_ffi.h"
#include "engine_capabilities_ffi.h"
#include "engine_services.h"
#include "../engine_func.h"

const OpenTTDEngineLoadingServices &GetRustEngineLoadingServices() noexcept
{
	static const OpenTTDEngineLoadingServices services{
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.identity = &GetRustCompanyIdentityServices(),
		.resolver = &GetRustVehicleResolverServices(),
		.shared = &GetRustSharedServices(),

		.engine_counts = _engine_counts,

		.can_allocate_item = []() noexcept { return Engine::CanAllocateItem(); },
		.clean_pool = []() noexcept { _engine_pool.CleanPool(); },
		.construct = [](VehicleType type, uint16_t internal_id) noexcept { return RustEngine(new Engine(type, internal_id)); },
		.construct_at = [](VehicleType type, uint16_t internal_id, uint16_t index) noexcept { new (EngineID{index}) Engine(type, internal_id); },
		.get_file_by_grfid = [](uint32_t grfid) noexcept -> const GRFFile * { return GetFileByGRFID(grfid); },
		.get_num_items = []() noexcept -> size_t { return Engine::GetNumItems(); },
		.get_pool_size = []() noexcept -> size_t { return Engine::GetPoolSize(); },
		.order_sort = RustVehicleOrderSort,
		.reload_newgrf_data = []() noexcept { ReloadNewGRFData(); },
	};
	return services;
}
