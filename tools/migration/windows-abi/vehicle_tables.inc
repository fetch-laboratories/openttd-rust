#pragma once
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"
#include "rust/window_ffi.h"
#include "window_type.h"
#include "widgets/vehicle_widget.h"
/* Complete typed tables exercise road cdecl calls without importing game globals.
 * These are boundary/lifetime checks, not a second simulation oracle. */
template <typename Function> struct VehicleUnused;
template <typename Result, typename... Args>
struct VehicleUnused<Result (OPENTTD_RUST_CALL *)(Args...) noexcept> {
	static Result OPENTTD_RUST_CALL Call(Args...) noexcept
	{
		CHECK(false);
		if constexpr (!std::is_void_v<Result>) return {};
	}
};
#define VEHICLE_UNUSED(table, field) table.field = VehicleUnused<decltype(table.field)>::Call
static OpenTTDVehicleMaintenanceServices _vehicle_maintenance_probe;
/* The window services every vehicle probe calls through; the first binding stays for the
 * process, so each probe binds this one table: details dirties are counted, and the vehicle
 * list classes ProcessOrders dirties for ships and aircraft are ignored. */
static size_t _vehicle_maintenance_details_dirty;
/* SetWindowWidgetDirty(WC_VEHICLE_VIEW, v->index, WID_VV_START_STOP), which a case expects:
 * it receives the window number; a call before the case sets it fails. */
static void (*_vehicle_start_stop_dirty)(int32_t number) noexcept = nullptr;
static void BindVehicleWindows()
{
	_vehicle_start_stop_dirty = nullptr; // No case inherits a previous case's expectation.
	static OpenTTDWindowServices windows{};
	windows.set_window_widget_dirty = [](uint16_t cls, int32_t number, int32_t widget) noexcept { CHECK(cls == WC_VEHICLE_VIEW && widget == WID_VV_START_STOP && _vehicle_start_stop_dirty != nullptr); _vehicle_start_stop_dirty(number); };
	windows.set_window_dirty = [](uint16_t cls, int32_t) noexcept {
		if (cls == WC_VEHICLE_DETAILS) ++_vehicle_maintenance_details_dirty;
	};
	windows.set_window_classes_dirty = [](uint16_t) noexcept {};
	openttd_rust_window_bind(&windows);
}
struct RoadTestTables {
	OpenTTDVehicleServices vehicle;
	OpenTTDGroundServices ground;
	OpenTTDGroundPhysicsServices physics{};
	OpenTTDVehicleServices physics_vehicle{};
	OpenTTDSharedServices shared;
	OpenTTDRoadLeaves leaves;
	explicit RoadTestTables(const OpenTTDSharedServices *world) : shared(*world)
	{
		VEHICLE_UNUSED(vehicle, base_viewport);
		VEHICLE_UNUSED(vehicle, destroy);
		VEHICLE_UNUSED(vehicle, engine);
		VEHICLE_UNUSED(vehicle, first_sprite);
		VEHICLE_UNUSED(vehicle, length_changed);
		VEHICLE_UNUSED(vehicle, pathfinding_result);
		VEHICLE_UNUSED(vehicle, play_sound);
		VEHICLE_UNUSED(vehicle, play_vehicle_sound);
		VEHICLE_UNUSED(vehicle, profit);
		VEHICLE_UNUSED(vehicle, record_from_shell);
		VEHICLE_UNUSED(vehicle, set_max_age);
		VEHICLE_UNUSED(vehicle, visits);
		VEHICLE_UNUSED(vehicle, write_breakdowns);
		VEHICLE_UNUSED(vehicle, write_calendar_service);
		VEHICLE_UNUSED(vehicle, write_economy_service);
		VEHICLE_UNUSED(vehicle, write_profit);
		VEHICLE_UNUSED(vehicle, write_reliability);
		vehicle.maintenance = &_vehicle_maintenance_probe;
		ground.physics = &physics;
		physics.vehicle = &physics_vehicle;
		VEHICLE_UNUSED(shared, depot_index);
		VEHICLE_UNUSED(shared, bridge_speed);
		VEHICLE_UNUSED(leaves, build_road_context);
		leaves.ground = &ground;
		leaves.shared = &shared;
		leaves.vehicle = &vehicle;
	}
	RoadTestTables(const RoadTestTables &) = delete;
	RoadTestTables &operator=(const RoadTestTables &) = delete;
};
#undef VEHICLE_UNUSED
