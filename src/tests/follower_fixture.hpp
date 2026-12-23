/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file follower_fixture.hpp Concrete tile layouts for production follower/search fixtures. */
#ifndef FOLLOWER_FIXTURE_HPP
#define FOLLOWER_FIXTURE_HPP
#include "../rust/movement_ffi.h"
#include "../rust/vehicle_record_ffi.h"
#include "fixture_map.hpp"
#include "../rust/ground_vehicle_ffi.h"
#include "../rust/shared_services_table.h"
#include "../rust/vehicle_services_table.h"
#include "../rust/orders_table.h"
#include "../rust/train_ffi.h"
#include "../rust/pbs_ffi.h"
#include "../tile_storage_type.h"
#include "../vehicle_type.h"
#include "../transport_type.h"
#include "../rust/train_state_ffi.h"
#include "../rust/road_ffi.h"
#include "../rail_map.h"
#include "../road_map.h"
#include "../tile_map.h"
#include <vector>
#include <memory>

struct FollowerFixture {
	inline static FollowerFixture *active;
	OpenTTDFixtureMap tiles;
	OpenTTDSharedServices shared{};
	OpenTTDMovementServices movement{};
	OpenTTDVehicleServices vehicle{};
	OpenTTDVehicle record{};
	OpenTTDOrdersLeaves orders{};
	OpenTTDVehicleOrderState order_state{};
	OpenTTDGroundPhysicsServices physics{};
	OpenTTDTrainServices train{};
	OpenTTDRailMapServices rail{};
	OpenTTDRailServices ground{};
	OpenTTDPbsServices pbs{};
	std::unique_ptr<OpenTTDVehicle, decltype(&openttd_rust_vehicle_record_delete)> train_record{openttd_rust_vehicle_record_new(nullptr, VEH_TRAIN), openttd_rust_vehicle_record_delete};
	OpenTTDTrainState *state = train_record->train;
	/** The road state the road cases read in place: a road vehicle of ROADTYPE_ROAD, powered on road. */
	std::unique_ptr<OpenTTDVehicle, decltype(&openttd_rust_vehicle_record_delete)> road_record{openttd_rust_vehicle_record_new(nullptr, VEH_ROAD), openttd_rust_vehicle_record_delete};
	OpenTTDRoadState *road = road_record->road;
	explicit FollowerFixture(uint32_t width = 64, uint32_t height = 64) : tiles(std::countr_zero(width), width * height) {
		active = this;
		record.shell = reinterpret_cast<OpenTTDVehicleShell *>(this);
		record.train = state;
		record.road = road;
		road->roadtype = ROADTYPE_ROAD;
		road->compatible_roadtypes = 1;
		record.first = &record;
		record.type = VEH_TRAIN;
		record.owner = 0;
		record.orders = &order_state;
		vehicle.record_from_shell = [](void *) noexcept { return &active->record; };
		shared.map = &tiles.statics;
		static constexpr bool forbid_90_deg = false;
		static const OpenTTDSettingAddresses settings = [] { OpenTTDSettingAddresses s{}; s.forbid_90_deg = &forbid_90_deg; return s; }();
		shared.settings = &settings;
		shared.mark_dirty = [](uint32_t) noexcept {};
		shared.movement = &movement;
		shared.pbs_services = [](const OpenTTDSharedServices *) noexcept -> const OpenTTDPbsServices * { return &active->pbs; };
		movement.shared = &shared; movement.vehicle = &vehicle; movement.train = &train;

		movement.road_type_speed = [](RoadType) noexcept -> uint16_t { return 0; };
		order_state.current_order.Get().max_speed = 40;
		movement.orders = &orders;
		ground.tracks = [](uint32_t t) noexcept { return static_cast<TrackBits>(active->tiles.base[t].m5 & 63); };
		rail.rail_reservation = [](uint32_t t) noexcept { return static_cast<TrackBits>(active->tiles.base[t].m2 & 63); };
		shared.rail_type_max_speed = [](const RailTypeInfo *) noexcept -> uint16_t { return 0; };
		train.physics = &physics; train.vehicle = &vehicle;
		pbs.shared = &shared; pbs.rail = &rail; pbs.train = &train;
		pbs.handle = [](const ::Train *) noexcept -> OpenTTDTrainHandle { return {&active->record, active->state}; };
		pbs.rail90 = [](uint8_t, uint8_t, bool def) noexcept { return def; };
		/* The rail type is the stand-in record's address; each is compatible with itself. */
		shared.rail_type_info = [](RailType type) noexcept { return reinterpret_cast<const RailTypeInfo *>(static_cast<uintptr_t>(type)); };
		shared.rail_type_compatible_railtypes = [](const RailTypeInfo *info) noexcept -> uint64_t { return uint64_t{1} << reinterpret_cast<uintptr_t>(info); };
		pbs.show_reservation = []() noexcept { return false; };
		state->compatible_railtypes = 1;
		state->railtypes = 1;
	}
	void Tile(uint32_t t, uint8_t kind, uint8_t bits = 0) { tiles.base[t] = {}; tiles.extended[t] = {}; tiles.base[t].type = kind << 4; tiles.base[t].m5 = bits; }
	OpenTTDVehicle *Vehicle() { return &record; }
};
#endif
