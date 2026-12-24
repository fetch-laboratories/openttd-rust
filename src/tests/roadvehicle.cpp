/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file roadvehicle.cpp Road owner lifetime and serialization-boundary evidence. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../roadveh.h"
#include "../train.h"
#include "../settings_type.h"
#include "../rust/services_road.h"
#include "../rust/vehicle_services.h"
#include "../rust/movement_ffi.h"
#include "../rust/tunnelbridge_command_ffi.h"
#include "abi_layout.hpp"
#include "fixture_map.hpp"
#include "../rust/service_table_check.hpp"
#include "../rust/shared_services_table.h"
#include "../rust/newgrf_vehicle_table.h"
#include "abi-record-setting_addresses.h"
#include "abi-visit-OpenTTDVehicleResolverServices.hpp"
#include "../safeguards.h"

TEST_CASE("Road vehicles - canonical path, nested save staging and indexed pool reuse")
{
	REQUIRE(Vehicle::CanAllocateItem(2));
	auto *a = new RoadVehicle();
	auto *b = new RoadVehicle();
	const VehicleID reused_index = a->index;
	CHECK(a->GetState() == 0);
	CHECK(a->GetFrame() == 0);
	CHECK(a->GetBlockedCounter() == 0);
	CHECK(a->GetOvertaking() == 0);
	CHECK(a->GetOvertakingCounter() == 0);
	CHECK(a->GetCrashedCounter() == 0);
	CHECK(a->GetReverseCounter() == 0);
	CHECK(a->PathSize() == 0);
	a->SetState(255);
	a->SetFrame(254);
	a->SetBlockedCounter(65535);
	a->SetOvertaking(253);
	a->SetOvertakingCounter(252);
	a->SetCrashedCounter(65534);
	a->SetReverseCounter(251);
	a->PathPush(TRACKDIR_X_NE, TileIndex(17));
	a->PathPush(TRACKDIR_Y_SE, TileIndex(23));
	CHECK(a->PathSize() == 2);
	CHECK(a->PathBack().tile == TileIndex(23));
	CHECK(a->PathBack().trackdir == TRACKDIR_Y_SE);
	auto copy = a->CopyPath();
	a->PathPop();
	CHECK(a->PathBack().tile == TileIndex(17));
	a->ReplacePath(copy);
	{
		RoadVehicleStateScope saving(a, false);
		CHECK(RoadVehicleStateScope::State() == 255);
		CHECK(RoadVehicleStateScope::Frame() == 254);
		CHECK(RoadVehicleStateScope::BlockedCounter() == 65535);
		CHECK(RoadVehicleStateScope::Overtaking() == 253);
		CHECK(RoadVehicleStateScope::OvertakingCounter() == 252);
		CHECK(RoadVehicleStateScope::CrashedCounter() == 65534);
		CHECK(RoadVehicleStateScope::ReverseCounter() == 251);
		CHECK(RoadVehicleStateScope::Path()[0].tile == TileIndex(17));
		RoadVehicleStateScope::PathTrackdirs().push_back(TRACKDIR_X_NE);
		{
			RoadVehicleStateScope loading(b, true);
			RoadVehicleStateScope::State() = 7;
			RoadVehicleStateScope::Frame() = 9;
			RoadVehicleStateScope::Path().emplace_back(TRACKDIR_Y_SE, TileIndex(31));
			CHECK(RoadVehicleStateScope::PathTrackdirs().empty());
			CHECK(b->GetState() == 0);
			CHECK(b->PathSize() == 0);
		}
		CHECK(b->GetState() == 7);
		CHECK(b->GetFrame() == 9);
		CHECK(b->PathBack().tile == TileIndex(31));
		CHECK(RoadVehicleStateScope::State() == 255);
		CHECK(RoadVehicleStateScope::PathTrackdirs().size() == 1);
		RoadVehicleStateScope::State() = 1;
		RoadVehicleStateScope::Path().clear();
	}
	CHECK(a->GetState() == 255); // Save/reference fixup does not mutate the owner.
	CHECK(a->PathSize() == 2);
	try {
		RoadVehicleStateScope loading(a, true);
		RoadVehicleStateScope::CrashedCounter() = 47;
		RoadVehicleStateScope::Path().pop_back();
		throw 1;
	} catch (int) {}
	CHECK(a->GetCrashedCounter() == 47);
	CHECK(a->PathSize() == 1); // Partial loads commit when the loader unwinds.
	CHECK(a->PathBack().tile == TileIndex(17));
	a->ClearPath();
	CHECK(a->PathSize() == 0);
	/* A cleaned pool deletes the shell without the bodies of a deletion, but
	 * the canonical owner's member deleter must still run before ID reuse. */
	_vehicle_pool.CleanPool();
	auto *loaded = new (reused_index) RoadVehicle();
	CHECK(loaded->index == reused_index);
	CHECK(loaded->GetState() == 0);
	CHECK(loaded->GetCrashedCounter() == 0);
	CHECK(loaded->PathSize() == 0);
	_vehicle_pool.CleanPool();
}

namespace {
int bridge_reads;
/* GetBridgeSpec(GetBridgeType(u->tile))->speed: the bridge tile below holds bridge type 9. */
uint16_t BridgeSpeed(BridgeType type) noexcept { ++bridge_reads; CHECK(type == 9); return 37; }
}
TEST_CASE("Road max speed - front reversal, later curve assignment and hidden bridges")
{
	const std::unique_ptr<OpenTTDVehicle, decltype(&openttd_rust_vehicle_record_delete)> front_states{openttd_rust_vehicle_record_new(nullptr, VEH_ROAD), openttd_rust_vehicle_record_delete}, tail_states{openttd_rust_vehicle_record_new(nullptr, VEH_ROAD), openttd_rust_vehicle_record_delete};
	OpenTTDRoadState *front = front_states->road, *tail = tail_states->road;
	OpenTTDVehicle record{}, tail_record{};
	OpenTTDGroundState ground{};
	OpenTTDVehicleOrderState orders{};
	record.ground = &ground; record.orders = &orders; record.road = front;
	tail_record.road = tail;
	auto *v = &record;
	uint8_t model = 0;
	OpenTTDSettingAddresses settings{}; settings.roadveh_acceleration_model = &model;
	/* One bridge tile (MP_TUNNELBRIDGE, bridge bit, type 9 in m6 bits 2..5) under both parts. */
	OpenTTDFixtureMap map{0, 1};
	map.base[0].type = MP_TUNNELBRIDGE << 4; map.base[0].m5 = 1 << 7; map.extended[0].m6 = 9 << 2;
	OpenTTDTunnelBridgeServices tunnel_bridge{}; tunnel_bridge.speed = BridgeSpeed;
	OpenTTDMovementServices movement{}; movement.tunnel_bridge = &tunnel_bridge;
	OpenTTDSharedServices shared{}; shared.map = &map.statics; shared.movement = &movement; shared.settings = &settings;
	OpenTTDRoadLeaves leaves{}; leaves.shared = &shared;
	for (model = 0; model < 2; ++model) for (uint16_t state = 0; state < 256; ++state) for (uint16_t tail_state = 0; tail_state < 256; ++tail_state) {
		for (uint8_t hidden : {0, 1, 2, 3}) for (uint8_t direction : {0, 1}) {
			front->state = static_cast<uint8_t>(state); tail->state = static_cast<uint8_t>(tail_state);
			struct { uint16_t max_track_speed, order_max_speed; } r{};
			record.next = &tail_record;
			tail_record.next = nullptr;
			r.max_track_speed = static_cast<uint16_t>(tail_state * 257);
			r.order_max_speed = static_cast<uint16_t>(state * 257);
			record.direction = 1;
			record.vehstatus = static_cast<uint8_t>((hidden & 1) | 128);
			ground.cache.cached_max_track_speed = r.max_track_speed; orders.current_order.Get().max_speed = r.order_max_speed;
			tail_record.direction = direction;
			tail_record.vehstatus = static_cast<uint8_t>((hidden >> 1) | 64);
			/* Pinned GetCurrentMaxSpeed loop: this->state, assignment (not min), then bridge. */
			int expected = r.max_track_speed, reads = 0;
			auto part_hidden = hidden & 1;
			for (auto [part_state, dir] : {std::pair{state, uint16_t{1}}, std::pair{tail_state, uint16_t{direction}}}) {
				if (model == AM_REALISTIC) {
					if (state <= RVSB_TRACKDIR_MASK && IsReversingRoadTrackdir(static_cast<Trackdir>(state))) { expected = r.max_track_speed / 2; break; }
					else if ((dir & 1) == 0) expected = r.max_track_speed * 3 / 4;
				}
				if (part_state == RVSB_WORMHOLE && !part_hidden) { expected = std::min(expected, 37 * 2); ++reads; }
				part_hidden = hidden >> 1;
			}
			bridge_reads = 0;
			CHECK(openttd_rust_road_max_speed(v, front, &leaves) == std::min(expected, r.order_max_speed * 2));
			CHECK(bridge_reads == reads);
		}
	}
}
TEST_CASE("Train record - native fields, canonical multihead links and indexed reuse")
{
	REQUIRE(Vehicle::CanAllocateItem());
	Train *front = new Train();
	Train *rear = new (VehicleID(37)) Train();
	CHECK(front->GetTrainFlags().base() == 0);
	CHECK(front->GetOtherMultiheadedPart() == nullptr);
	front->SetOtherMultiheadedPart(rear);
	rear->SetOtherMultiheadedPart(front);
	CHECK(front->GetRustState()->other_multiheaded_part == rear->record);
	CHECK(rear->GetOtherMultiheadedPart() == front);
	front->GetRustState()->flags = 0x8001;
	front->GetRustState()->cached_curve_speed_mod = -32768;
	CHECK(front->GetTrainFlags().base() == 0x8001);
	CHECK(front->GetCachedCurveSpeedMod() == -32768);
	front->SetCrashAnimPos(65535);
	CHECK(front->GetRustState()->crash_anim_pos == 65535);
	_vehicle_pool.CleanPool();
	rear = new (VehicleID(37)) Train();
	CHECK(rear->GetOtherMultiheadedPart() == nullptr);
	CHECK(rear->GetRustState()->crash_anim_pos == 0);
	_vehicle_pool.CleanPool();
}
TEST_CASE("Vehicle resolver - boundary layouts and complete service table")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-vehicle_resolver.inc"
	CHECK(AbiServicesComplete(GetRustVehicleResolverServices()));
}
TEST_CASE("NewGRF cache - invalidation and indexed reuse")
{
	auto check = [](Vehicle *v) {
		NewGRFCache &cache = v->Record().grf_cache;
		CHECK(cache == NewGRFCache{});
		cache.consist_cargo_information = 0x12345678;
		cache.cache_valid = 31;
		v->InvalidateNewGRFCache();
		CHECK(cache.cache_valid == 0);
		CHECK(cache.consist_cargo_information == 0x12345678);
	};
	REQUIRE(Vehicle::CanAllocateItem());
	auto *v = new RoadVehicle();
	auto id = v->index;
	check(v);
	_vehicle_pool.CleanPool();
	v = new (id) RoadVehicle();
	check(v);
	check(new (VehicleID(37)) Train());
	_vehicle_pool.CleanPool();
	/* The base Effect shell has no engine/company pre-destructor requirements. */
	REQUIRE(Vehicle::CanAllocateItem());
	auto *effect = new Vehicle(VEH_EFFECT);
	id = effect->index;
	check(effect);
	openttd_rust_vehicle_delete(effect->record, &GetRustVehicleServices());
	effect = new (id) Vehicle(VEH_EFFECT);
	check(effect);
	openttd_rust_vehicle_delete(effect->record, &GetRustVehicleServices());
}
TEST_CASE("Road tick prologue - actual scalar places and nonfront entry")
{
	REQUIRE(Vehicle::CanAllocateItem());
	auto *v = new RoadVehicle();
	v->Record().subtype = 1 << GVSF_FRONT;
	CHECK(v->record->road == v->GetRustState());
	v->Record().running_ticks = UINT8_MAX;
	v->Record().consist->current_order_time = INT32_MAX;

	v->Record().subtype = 0;
	v->Record().tick_counter = UINT8_MAX;
	/* Actual nonfront entry consumes no front-only place, callback or command slot. */
	CHECK(openttd_rust_road_tick(RustVehicle(v), v->GetRustState(), &GetRustRoadLeaves(), nullptr));
	CHECK(v->Record().tick_counter == 0);
	CHECK(v->Record().running_ticks == UINT8_MAX);
	CHECK(v->Record().consist->current_order_time == INT32_MAX);
	_vehicle_pool.CleanPool();
}
TEST_CASE("Road links - ground owners follow the current consist")
{
	REQUIRE(Vehicle::CanAllocateItem(3));
	auto *front = new RoadVehicle();
	auto *a = new RoadVehicle();
	auto *b = new RoadVehicle();
	for (auto *tail : {a, b}) {
		openttd_rust_vehicle_set_next(front->record, tail->record);
		CHECK(front->record->next == tail->record);
		CHECK(front->record->next->road == tail->GetRustState());
		CHECK(&front->record->next->ground->cache == tail->GetGroundVehicleCache());
		CHECK(static_cast<void *>(tail->record->ground) != static_cast<void *>(tail->record->road));
	}
	openttd_rust_vehicle_set_next(front->record, nullptr);
	CHECK(front->record->next == nullptr);
	_vehicle_pool.CleanPool();
}
