/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_adapter.hpp Native pool/configuration/display services only. */
#include "engine_ffi.h"
#include "vehicle_services.h"
#include "company_services.h"
#include "company_adapter.h"
#include "settings_services.h"
#include "engine_services.h"
#include "presentation_services.h"
#include "environment_services.h"
#include "type_availability_services.h"
#include "engine_capabilities_ffi.h"
#include "company_identity_ffi.h"
static_assert(sizeof(EngineID) == sizeof(uint16_t) && sizeof(StringID) == sizeof(uint32_t));
const OpenTTDTypeAvailabilityServices &GetRustTypeAvailabilityServices() noexcept
{
	static const OpenTTDTypeAvailabilityServices services{
		.avail_railtypes = RustCompanyRailTypes,
		.avail_roadtypes = RustCompanyRoadTypes,
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.environment = &GetRustEnvironmentServices(),
		.identity = &GetRustCompanyIdentityServices(),
		.road_badges = [](const RoadTypeInfo *rti) noexcept -> OpenTTDBadgeSpan { return {rti->badges.data(), rti->badges.size()}; },
		.road_cost_multiplier = [](const RoadTypeInfo *rti) noexcept { return rti->cost_multiplier; },
		.road_flags = [](const RoadTypeInfo *rti) noexcept { return rti->flags.base(); },
		.road_info = [](RoadType rt) noexcept { return GetRoadTypeInfo(rt); },
		.road_introduces_roadtypes = [](const RoadTypeInfo *rti) noexcept { return rti->introduces_roadtypes.base(); },
		.road_introduction_date = RustRoadTypeIntroductionDate,
		.road_introduction_required_roadtypes = [](const RoadTypeInfo *rti) noexcept { return rti->introduction_required_roadtypes.base(); },
		.road_label = [](const RoadTypeInfo *rti) noexcept { return rti->label; },
		.road_maintenance_multiplier = [](const RoadTypeInfo *rti) noexcept { return rti->maintenance_multiplier; },
		.road_powered_roadtypes = [](const RoadTypeInfo *rti) noexcept { return rti->powered_roadtypes.base(); },
		.shared = &GetRustSharedServices(),
	};
	return services;
}
const OpenTTDEngineServices &EngineServices() noexcept
{
	static const OpenTTDEngineServices services{
		.add_remove_engine_from_autoreplace_and_build_windows = [](VehicleType type) noexcept { AddRemoveEngineFromAutoreplaceAndBuildWindows(type); },
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.company = &GetRustCompanyServices(),
		.get_engine_category_name = [](uint16_t engine) noexcept { return GetEngineCategoryName(EngineID{engine}); },
		.rng = &GetRustRandomServices(),
		.shared = &GetRustSharedServices(),
		.show_engine_preview_window = [](uint16_t engine) noexcept { ShowEnginePreviewWindow(EngineID{engine}); },
		.types = &GetRustTypeAvailabilityServices(),
	};
	return services;
}
