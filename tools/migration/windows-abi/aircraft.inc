#pragma once
#include "rust/aircraft_ffi.h"
#include "rust/engine_capabilities_ffi.h"
#include "rust/vehicle_visits_ffi.h"
#include "aircraft-boundary.hpp"
#include "vehicle-callbacks.hpp"

#include "vehicle_tables.inc"
#include "controller-orders.hpp"
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"

/* Direct callbacks reenter with the same live scalar allocation. Deletion models
 * Aircraft::PreDestructor releasing airport blocks before freeing that owner. */
static struct AircraftBoundaryProbe {
	OpenTTDVehicleServices vehicle_services;
	OpenTTDSharedServices shared_services;
	OpenTTDAircraftLeaves leaves;
	OpenTTDAircraftVehicle vehicle;
	OpenTTDVehicle record{}, shadow{}, rotor{};
	std::unique_ptr<ControllerOrders> order_owner;
	OpenTTDVehicleCommonServices common{};
	OpenTTDVehicleRefitServices refit{};
	OpenTTDVehicleVisits visits{};
	uint64_t blocks = UINT64_MAX;
	unsigned orders = 0, deleted = 0, moves = 0;
	OpenTTDConsistState consist{};


	bool live = true;
} aircraft_probe;
static void AircraftDirectBoundary()
{
	BindVehicleWindows();
	auto &p = aircraft_probe;
	p.record.consist = &p.consist;
	p.record.shell = reinterpret_cast<OpenTTDVehicleShell *>(&p.record);
	p.record.type = 3;
	p.record.z_pos = 1;
	p.shadow.type = 3; p.shadow.subtype = 4; p.record.next = &p.shadow;
	p.shadow.shell = reinterpret_cast<OpenTTDVehicleShell *>(&p.shadow);
	p.leaves = AircraftTestLeaves(p.vehicle_services, p.shared_services);
	auto &vehicle = p.vehicle_services;
	auto &shared = p.shared_services;
	auto &leaves = p.leaves;
	/* Every entry loads the map descriptor, including the disaster flight helpers below. */
	static OpenTTDFixtureMap disaster_map{6, 4096};
	shared.map = &disaster_map.statics;
	vehicle.maintenance = &_vehicle_maintenance_probe;
	vehicle.visits = []() noexcept -> const OpenTTDVehicleVisits * {
		auto &o = *aircraft_probe.order_owner;
		CHECK(o.vehicle->current_order.type == 3 || o.vehicle->current_order.type == 5);
		CHECK(aircraft_probe.visits.refit->common->orders == &o.services);
		return &aircraft_probe.visits;
	};
	p.order_owner = std::make_unique<ControllerOrders>(&vehicle);
	p.record.orders = p.order_owner->vehicle.get();
	p.common.orders = &p.order_owner->services;
	p.refit.common = &p.common;
	p.visits.refit = &p.refit;
	vehicle.orders = []() noexcept -> const OpenTTDOrdersLeaves * { return &aircraft_probe.order_owner->services; };
	p.order_owner->services.invalidate_vehicle_order = [](void *shell, int32_t reason) noexcept {
		CHECK(shell == aircraft_probe.vehicle.handle && reason == -2);
		auto v = aircraft_probe.vehicle;
		CHECK(aircraft_probe.live);
		aircraft_probe.orders++;
		openttd_rust_aircraft_cache(&aircraft_probe.leaves, v, true);
		v.state->pos = 19;
		aircraft_probe.order_owner->vehicle->current_order.type = 3;
	};
	static OpenTTDEngine *engine_record;
	static OpenTTDVehicleResolverServices resolver{};
	auto &capabilities = AircraftTestCapabilities(vehicle, shared);
	capabilities.engine = [](uint16_t) noexcept -> const OpenTTDEngine * { return engine_record; };
	resolver.capabilities = &capabilities;
	resolver.shared = &shared;
	resolver.vehicle = &vehicle;
	vehicle.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	engine_record = openttd_rust_engine_new();
	const OpenTTDEngineDefaults defaults{};
	openttd_rust_engine_construct(engine_record, &defaults, VEH_AIRCRAFT, UINT16_MAX);
	engine_record->vehicle_info.aircraft.max_range = 41;
	engine_record->info.cargo_age_period = 71;
	vehicle.engine = [](OpenTTDVehicle *) noexcept -> const OpenTTDEngine * { return engine_record; };
	/* GetVehicleProperty runs the production resolver over the engine's native group: its
	 * speed callback answers 200, and the cargo age and range callbacks fail, so the caches
	 * take the fallbacks 71 and 41. */
	p.record.first = p.shadow.first = &p.record;
	resolver.cargo_type = [](OpenTTDVehicle *) noexcept -> uint8_t { return 0; };
	static uint16_t speed_answer;
	speed_answer = 200;
	FixtureVehicleCallbacks<[](const SpriteGroup *, OpenTTDResolverObject *ro) noexcept {
		CHECK(ro->callback == CBID_VEHICLE_MODIFY_PROPERTY);
		if (ro->callback_param1 == 0x0C) return FixtureCallbackResult(speed_answer);
		CHECK(ro->callback_param1 == 0x1C || ro->callback_param1 == 0x1F);
		return FixtureCallbackResult(CALLBACK_FAILED);
	}>(shared, engine_record);
	p.record.subtype = 2;
	p.vehicle = {&p.record, openttd_rust_aircraft_state_new(), 17};
	p.record.aircraft = p.shadow.aircraft = p.vehicle.state;
	resolver.index = [](OpenTTDVehicle *) noexcept -> uint32_t { return 18; };
	CHECK(openttd_test_aircraft_event(&leaves, p.vehicle, false));
	CHECK(p.orders == 1 && p.vehicle.state->pos == 19 && p.vehicle.state->cached_max_range == 41 && p.vehicle.state->cached_max_range_sqr == 1681);
	CHECK(p.record.cached_max_speed == 2560 && p.record.cached_cargo_age_period == 71 && p.shadow.cached_cargo_age_period == 71);
	/* A failed speed callback takes the fallback 0, so the cache takes the engine's speed;
	 * a 200 answer restores the cache the rest of this probe expects. */
	engine_record->vehicle_info.aircraft.max_speed = 37;
	speed_answer = CALLBACK_FAILED;
	openttd_rust_aircraft_cache(&leaves, p.vehicle, true);
	CHECK(p.record.cached_max_speed == 37);
	speed_answer = 200;
	openttd_rust_aircraft_cache(&leaves, p.vehicle, true);
	CHECK(p.record.cached_max_speed == 2560);
	/* A ProcessOrders callback replaces the order with OT_DUMMY. HandleLoading
	 * advances both indices even on the second call of a tick. */
	auto second = openttd_rust_order_vector_data(p.order_owner->vector.get())[0];
	openttd_rust_order_vector_insert(p.order_owner->vector.get(), 1, &second);
	p.order_owner->vehicle->current_order.type = 0;
	p.order_owner->services.invalidate_vehicle_order = [](void *, int32_t reason) noexcept {
		CHECK(reason == -2 || reason == 0);
		if (reason == -2) aircraft_probe.order_owner->vehicle->current_order.type = 5;
		if (reason == 0) {
			CHECK(aircraft_probe.order_owner->vehicle->current_order.type == 5);
			aircraft_probe.order_owner->vehicle->current_order.type = 3;
		}
	};
	CHECK(openttd_test_aircraft_event(&leaves, p.vehicle, true));
	CHECK(p.consist.cur_real_order_index == 1 && p.consist.cur_implicit_order_index == 1);
	leaves.station = [](uint16_t) noexcept -> const OpenTTDStation * { CHECK(aircraft_probe.live); return reinterpret_cast<const OpenTTDStation *>(&aircraft_probe); };
	leaves.airport_tile = [](const OpenTTDStation *) noexcept { return uint32_t{7}; };
	AircraftTestAirportServices().fta = [](const AirportSpec *) noexcept -> const AirportFTAClass * { return reinterpret_cast<const AirportFTAClass *>(&aircraft_probe); };
	leaves.airport_blocks = [](const OpenTTDStation *) noexcept { CHECK(aircraft_probe.live); return &aircraft_probe.blocks; };
	leaves.node = [](const void *ap, uint8_t) noexcept -> const void * { return ap; };
	leaves.fta_blocks = [](const void *) noexcept { return uint64_t{1} << 9; };
	vehicle.destroy = [](OpenTTDVehicle * handle) noexcept {
		CHECK(handle == aircraft_probe.vehicle.handle);
		auto v = aircraft_probe.vehicle;
		CHECK(aircraft_probe.live && v.state->crashed_counter == 10002);
		openttd_rust_aircraft_release_blocks(&aircraft_probe.leaves, v);
		CHECK((aircraft_probe.blocks & ((uint64_t{1} << 8) | (uint64_t{1} << 9) | (uint64_t{1} << 29))) == 0);
		openttd_rust_aircraft_state_destroy(v.state);
		aircraft_probe.live = false;
		aircraft_probe.deleted++;
	};
	p.record.vehstatus = 128;
	p.vehicle.state->targetairport = 7;
	p.vehicle.state->crashed_counter = 9999;
	CHECK(!openttd_test_aircraft_event(&leaves, p.vehicle, false));
	CHECK(!p.live && p.deleted == 1);
	/* A disaster has its own flags and no Aircraft state, even with subtype zero. */
	shared.map_max_x = shared.map_max_y = []() noexcept { return uint32_t{63}; };

	p.record.subtype = 0; p.record.type = 4; p.record.direction = 4; p.record.z_pos = 0; p.record.cached_max_speed = 1;
	uint8_t disaster_flags = 0;
	int32_t min = 0, max = 0;
	OpenTTDAircraftVehicle disaster{&p.record, nullptr, 81};
	openttd_rust_aircraft_flight_bounds(&leaves, disaster, &min, &max);
	CHECK(min == 30 && max == 270);
	CHECK(openttd_rust_aircraft_flight_level(&leaves, disaster, &disaster_flags, false) == 1 && disaster_flags == 4);
	CHECK(openttd_rust_aircraft_flight_level(&leaves, disaster, &disaster_flags, true) == 2 && disaster_flags == 4);
	std::printf("aircraft direct nested mutation, live block release/deletion and disaster flight identity passed\n");
	vehicle.engine = nullptr;
	openttd_rust_engine_destroy(std::exchange(engine_record, nullptr));
}
/* Concrete gaps: native callbacks can replace order fields/rotor counters and
 * direction/progress after the pre-speed observation. This probe forbids stale
 * snapshots at those original observation phases, using the production Rust entry. */
static void AircraftPhaseBoundary()
{
	BindVehicleWindows();
	auto &p = aircraft_probe;
	p = {};
	p.record.consist = &p.consist;
	p.record.shell = reinterpret_cast<OpenTTDVehicleShell *>(&p.record);
	p.record.type = 3;
	p.record.z_pos = 1;
	p.shadow.type = 3; p.shadow.subtype = 4; p.record.next = &p.shadow;
	p.shadow.shell = reinterpret_cast<OpenTTDVehicleShell *>(&p.shadow);
	p.leaves = AircraftTestLeaves(p.vehicle_services, p.shared_services);
	auto &v = p.vehicle_services;
	auto &s = p.shared_services;
	auto &leaves = p.leaves;
	static OpenTTDFixtureMap map{6, 4096};
	s.map = &map.statics;
	std::unique_ptr<OpenTTDAircraftState, decltype(&openttd_rust_aircraft_state_destroy)> state{openttd_rust_aircraft_state_new(), openttd_rust_aircraft_state_destroy};
	p.vehicle = {&p.record, state.get(), 17};

	p.record.tick_counter = 7;
	p.consist.current_order_time = 40;
	p.shadow.next = &p.rotor; p.rotor.type = 3; p.rotor.subtype = 6; p.rotor.vehstatus = 1;
	p.rotor.shell = reinterpret_cast<OpenTTDVehicleShell *>(&p.rotor);
	p.record.aircraft = p.shadow.aircraft = p.rotor.aircraft = state.get();
	static OpenTTDVehicleResolverServices resolver{};
	resolver.index = [](OpenTTDVehicle *record) noexcept -> uint32_t { return record == &aircraft_probe.shadow ? 18 : 19; };
	resolver.capabilities = &AircraftTestCapabilities(v, s);
	resolver.shared = &s;
	resolver.vehicle = &v;
	v.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	v.maintenance = &_vehicle_maintenance_probe;
	p.order_owner = std::make_unique<ControllerOrders>(&v);
	p.record.orders = p.order_owner->vehicle.get();
	v.orders = []() noexcept -> const OpenTTDOrdersLeaves * { return &aircraft_probe.order_owner->services; };
	p.order_owner->services.invalidate_vehicle_order = [](void *, int32_t reason) noexcept { CHECK(reason == -2); aircraft_probe.orders++; aircraft_probe.order_owner->vehicle->current_order.type = 4; };
	v.visits = []() noexcept -> const OpenTTDVehicleVisits * { return nullptr; };
	CHECK(openttd_rust_aircraft_tick(&leaves, p.vehicle));
	CHECK(p.record.tick_counter == 8 && p.record.running_ticks == 1 && p.orders == 2 && p.consist.current_order_time == 41);

	/* A speed change dirties the native widget before direction/progress are
	 * read. Their mutation yields exactly one move; a stale snapshot yields none. */

	p.record.subtype = 2;
	p.order_owner->vehicle->current_order = openttd_rust_order_vector_data(p.order_owner->vector.get())[0];
	p.vehicle.state->state = 14; p.vehicle.state->targetairport = 7;
	leaves.station = [](uint16_t station) noexcept { CHECK(station == 7); return reinterpret_cast<const OpenTTDStation *>(&aircraft_probe); };
	leaves.airport_tile = [](const OpenTTDStation *) noexcept { return uint32_t{0}; }; leaves.rotation = [](const OpenTTDStation *) noexcept { return uint8_t{0}; }; leaves.airport_width = leaves.airport_height = [](const OpenTTDStation *) noexcept { return uint8_t{8}; };
	AircraftTestAirportServices().fta = [](const AirportSpec *) noexcept -> const AirportFTAClass * { return reinterpret_cast<const AirportFTAClass *>(&aircraft_probe); };
	leaves.moving = [](const void *, uint8_t) noexcept { return OpenTTDAircraftMoving{16, 0, 16, 0}; };
	s.map_max_x = s.map_max_y = []() noexcept { return uint32_t{63}; };
	static constexpr uint8_t plane_speed = 1;
	static const OpenTTDSettingAddresses settings = [] { OpenTTDSettingAddresses a{}; a.plane_speed = &plane_speed; return a; }();
	s.settings = &settings;
	p.record.acceleration = 8; p.record.cached_max_speed = 100;
	_vehicle_start_stop_dirty = [](int32_t number) noexcept { CHECK(number == 17); aircraft_probe.record.direction = DIR_SW; aircraft_probe.record.progress = 255; };
	/* Both callbacks mutate canonical inputs. Subtype must be loaded after
	 * UpdatePosition, then z after the rotor callback, rather than on acquisition. */
	leaves.viewport = [](OpenTTDAircraftVehicle) noexcept { aircraft_probe.moves++; aircraft_probe.record.subtype = 0; aircraft_probe.record.z_pos = 17; };
	leaves.rotor_image = [](OpenTTDAircraftVehicle) noexcept { CHECK(aircraft_probe.record.z_pos == 17); aircraft_probe.record.z_pos = 25; };
	p.shadow.y_pos = -3;
	static OpenTTDSharedServices movement_world{};
	movement_world.map = &map.statics;
	static OpenTTDMovementServices movement{};
	movement.shared = &movement_world;
	s.movement = &movement;
	leaves.copy_sprite = [](OpenTTDVehicle *, OpenTTDVehicle *) noexcept {};
	v.base_viewport = [](OpenTTDVehicle *) noexcept {};
	CHECK(openttd_test_aircraft_event(&leaves, p.vehicle, false));
	CHECK(p.moves == 1 && p.record.x_pos == 1 && p.record.y_pos == 0 && p.record.progress == 1);
	p.record.subtype = 2; p.record.z_pos = 1;
	openttd_rust_aircraft_position(&leaves, p.vehicle, 1, 0, 1);
	CHECK(p.moves == 2 && p.record.z_pos == 25);
	openttd_rust_occupancy_update(nullptr, p.vehicle.handle, true);
	openttd_rust_occupancy_update(nullptr, &aircraft_probe.shadow, true);
	std::printf("aircraft rotor/order/loading phases and post-dirty motion mutation passed\n"); _vehicle_start_stop_dirty = nullptr;
}

static void AircraftOwnership()
{
	std::unique_ptr<OpenTTDAircraftState, decltype(&openttd_rust_aircraft_state_destroy)> state{openttd_rust_aircraft_state_new(), openttd_rust_aircraft_state_destroy};
	std::unique_ptr<uint64_t, decltype(&openttd_rust_airport_blocks_destroy)> airport{openttd_rust_airport_blocks_new(), openttd_rust_airport_blocks_destroy};
	CHECK(state->targetairport == 65535 && state->last_direction == 255 && state->cached_max_range_sqr == 0 && *airport == 0);
	uint8_t &position = state->pos; uint16_t &counter = state->crashed_counter; uint64_t &blocks = *airport;
	position = 255; counter = 65535; blocks = UINT64_MAX; state->cached_max_range = 65535; state->cached_max_range_sqr = UINT32_MAX;
	CHECK(state->pos == 255 && state->crashed_counter == 65535 && *airport == UINT64_MAX && state->cached_max_range == 65535 && state->cached_max_range_sqr == UINT32_MAX);
	std::printf("aircraft_airport_canonical_scalar_lifetime passed\n");
}
ABI_PROBE(AircraftDirectBoundary);
ABI_PROBE(AircraftOwnership);
ABI_PROBE(AircraftPhaseBoundary);
