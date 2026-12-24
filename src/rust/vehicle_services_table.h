/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_services_table.h The base and ground vehicle service tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_VEHICLE_SERVICES_TABLE_H
#define RUST_VEHICLE_SERVICES_TABLE_H
#include "vehicle_ffi.h"

enum VehicleSoundEvent : uint8_t;
enum class GRFBug : uint8_t;
struct OpenTTDOrdersLeaves;
struct RustPoolDescriptor;
struct OpenTTDVehicleMaintenanceServices;
struct OpenTTDVehicleResolverServices;
struct OpenTTDVehicleVisits;
struct OpenTTDVehicleServices {
	void (OPENTTD_RUST_CALL *base_viewport)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(base_viewport);
	bool (*can_allocate)(size_t) noexcept OPENTTD_SERVICE_DEFAULT(can_allocate);
	void (*delete_depot_highlight)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(delete_depot_highlight);
	void (*delete_group_highlight)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(delete_group_highlight);
	void (OPENTTD_RUST_CALL *destroy)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(destroy);
	const RustPoolDescriptor *const *engine_pool; ///< `&_engine_pool.descriptor`.
	void (*get_image)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(get_image);
	void (OPENTTD_RUST_CALL *length_changed)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(length_changed);
	void (*load_viewport)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(load_viewport);
	const OpenTTDVehicleMaintenanceServices *maintenance;
	void (*mark_all_viewports_dirty)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(mark_all_viewports_dirty);
	OpenTTDVehicle *(*new_vehicle)(VehicleType) noexcept OPENTTD_SERVICE_DEFAULT(new_vehicle);
	const OpenTTDVehicleResolverServices *(*newgrf)() noexcept OPENTTD_SERVICE_DEFAULT(newgrf);
	const OpenTTDOrdersLeaves *(*orders)() noexcept OPENTTD_SERVICE_DEFAULT(orders);
	void (*play_leave_station_sound)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(play_leave_station_sound);
	void (OPENTTD_RUST_CALL *play_sound)(OpenTTDVehicle *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(play_sound);
	bool (OPENTTD_RUST_CALL *play_vehicle_sound)(OpenTTDVehicle *, VehicleSoundEvent) noexcept OPENTTD_SERVICE_DEFAULT(play_vehicle_sound);
	void (*remove_from_viewport_hash)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(remove_from_viewport_hash);
	void (*show_newgrf_vehicle_error)(uint16_t, uint32_t, uint32_t, GRFBug, bool) noexcept OPENTTD_SERVICE_DEFAULT(show_newgrf_vehicle_error);
	void (*stop_global_follow)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(stop_global_follow);
	void (*update_delta)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(update_delta);
	const OpenTTDVehicleVisits *(*visits)() noexcept OPENTTD_SERVICE_DEFAULT(visits);
};
struct OpenTTDGroundPhysicsServices;
struct OpenTTDGroundServices {
	const OpenTTDGroundPhysicsServices *physics;
};
#endif /* RUST_VEHICLE_SERVICES_TABLE_H */
