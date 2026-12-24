/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_articulated_services.hpp Native specification, pool and shell leaves. */
#include "services_road.h"
template <class T> static OpenTTDVehicle *VehicleArticNew() noexcept { return (new T())->record; }
const OpenTTDVehicleArticulatedServices &GetRustVehicleArticulatedServices() noexcept
{
	static const OpenTTDVehicleArticulatedServices services{
		.refit = &GetRustVehicleRefitServices(),
		.new_train = VehicleArticNew<Train>, .new_road = VehicleArticNew<RoadVehicle>,
	};
	return services;
}
