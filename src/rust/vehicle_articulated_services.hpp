/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_articulated_services.hpp Native specification, pool and shell leaves. */
#include "services_road.h"
template <class T> static void *VehicleArticNew() noexcept { return new T(); }
static void VehicleArticCopyRoadtype(void *shell, void *head) noexcept { RoadVehicle *v = static_cast<RoadVehicle *>(shell); const auto *first = static_cast<const RoadVehicle *>(head); v->roadtype = RustRoadVehicleType(first); v->compatible_roadtypes = first->compatible_roadtypes; }
template <class T> static void VehicleArticMark(void *v) noexcept { static_cast<T *>(v)->SetArticulatedPart(); }
static void VehicleArticBuildYear(void *shell, int32_t year) noexcept { static_cast<Vehicle *>(shell)->build_year = TimerGameCalendar::Year{year}; }
const OpenTTDVehicleArticulatedServices &GetRustVehicleArticulatedServices() noexcept
{
	static const OpenTTDVehicleArticulatedServices services{
		.build_year = VehicleArticBuildYear,
		.refit = &GetRustVehicleRefitServices(),
		.new_train = VehicleArticNew<Train>, .new_road = VehicleArticNew<RoadVehicle>,
		.copy_roadtype = VehicleArticCopyRoadtype,
		.mark_train = VehicleArticMark<Train>, .mark_road = VehicleArticMark<RoadVehicle>,
		.random_bits = RustOpaqueVehicleInvoke<RustVehicleSetRandomBits, uint16_t>,
		.flip_image = RustOpaqueVehicleInvoke<RustVehicleFlipImage>,
	};
	return services;
}
