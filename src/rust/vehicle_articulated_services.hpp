/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_articulated_services.hpp The articulated construction table. */
#include "services_road.h"
const OpenTTDVehicleArticulatedServices &GetRustVehicleArticulatedServices() noexcept
{
	static const OpenTTDVehicleArticulatedServices services{
		.refit = &GetRustVehicleRefitServices(),
	};
	return services;
}
