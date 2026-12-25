/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file engine_loading_services.hpp The engine pool's allocation and NewGRF file lookups for engine loading. */
#include "afterload_ffi.h"
#include "engine_loading_ffi.h"
#include "company_identity_ffi.h"
#include "engine_capabilities_ffi.h"
#include "engine_services.h"
#include "../engine_func.h"
#include "../vehicle_func.h"

const OpenTTDEngineLoadingServices &GetRustEngineLoadingServices() noexcept
{
	static const OpenTTDEngineLoadingServices services{
		.after_load = []() noexcept { return &GetRustAfterLoadServices(); },
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.construct = [](uint8_t type, uint16_t internal_id) noexcept { return RustEngine(new Engine(static_cast<VehicleType>(type), internal_id)); },
		.construct_at = [](uint8_t type, uint16_t internal_id, uint16_t index) noexcept { new (EngineID{index}) Engine(static_cast<VehicleType>(type), internal_id); },
		.identity = &GetRustCompanyIdentityServices(),
		.is_valid_image_index_aircraft = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_AIRCRAFT>(image_index); },
		.is_valid_image_index_road = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_ROAD>(image_index); },
		.is_valid_image_index_ship = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_SHIP>(image_index); },
		.is_valid_image_index_train = [](uint8_t image_index) noexcept { return IsValidImageIndex<VEH_TRAIN>(image_index); },
		.pool = &_engine_pool.owner,
		.resolver = &GetRustVehicleResolverServices(),
		.shared = &GetRustSharedServices(),
	};
	return services;
}
