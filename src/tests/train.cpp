/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file train.cpp Train reservation assertion policy and speed limit branches not observable in semantic saves. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../bridge.h"
#include "../core/backup_type.hpp"
#include "../rust/train_ffi.h"
#include "../rust/ground_vehicle_ffi.h"
#include "../rust/shared_services_table.h"
#include "abi-record-setting_addresses.h"
#include "abi-record-ground.h"
#include "../rust/train_reservation_ffi.h"
#include "../rust/services_assert.h"
#include "../tile_type.h"
#include "../track_type.h"
#include "follower_fixture.hpp"

namespace {
unsigned _reservation_assert_failures;
/* The archive asserts exactly where this build does (cargo feature native-assert). */
#if !defined(NDEBUG) || defined(WITH_ASSERT)
constexpr bool _reservation_asserts = true;
#else
constexpr bool _reservation_asserts = false;
#endif
}

TEST_CASE("Train reservation - native front-engine assertion precedes depot return")
{
	for (bool front : {false, true}) {
		CAPTURE(front);
		FollowerFixture map;
		map.Tile(23, MP_RAILWAY, (3 << 6) | DIAGDIR_SW); // A rail depot facing away from the train.
		map.record.subtype = front ? 1 : 0;
		map.record.tile = 23;
		map.record.direction = DIR_NE;
		map.state->track = TRACK_BIT_X;
		_reservation_assert_failures = 0;
		/* A null table replaces only the failure entry. */
		openttd_rust_assert_bind([](const char *, size_t, const char *, size_t, uint32_t) noexcept { ++_reservation_assert_failures; }, nullptr);
		openttd_rust_train_reservation_free({map.Vehicle(), map.state}, &map.train, &map.shared);
		openttd_rust_assert_bind(RustAssertFailed, &GetRustSharedServices());
		CHECK(_reservation_assert_failures == unsigned(_reservation_asserts && !front));
	}
}

TEST_CASE("Train speed - depot break and wormhole limits")
{
	/* Abort defaults stand for every service the original loop must not reach. */
	FollowerFixture map;
	OpenTTDGroundState ground{};
	map.record.ground = &ground;
	map.record.tile = 23;
	ground.cache.cached_max_track_speed = 200;
	map.record.cur_speed = 100;
	map.order_state.current_order.Get().max_speed = 160;
	const OpenTTDTrainHandle handle{map.Vehicle(), map.state};
	map.state->cached_max_curve_speed = 180;
	uint8_t acceleration = 0;
	OpenTTDSettingAddresses settings{};
	settings.train_acceleration_model = &acceleration;
	map.shared.settings = &settings;
	/* A bridge head of type 9 (m6 bits 2..5), whose specification holds the speed. */
	map.Tile(23, MP_TUNNELBRIDGE, 1 << 7);
	map.tiles.extended[23].m6 = 9 << 2;
	AutoRestoreBackup bridge_speed(_bridge[9].speed, uint16_t{90});
	struct Case { TrackBits track; uint8_t status; int speed; };
	for (uint64_t model : {0, 1}) {
		acceleration = static_cast<uint8_t>(model);
		for (const Case test : {
			Case{TRACK_BIT_X, 0, 160},
			Case{TRACK_BIT_WORMHOLE, 1, 160},
			Case{TRACK_BIT_WORMHOLE, 0, 90},
			Case{TRACK_BIT_DEPOT, 0, model == 1 ? 61 : 160},
		}) {
			CAPTURE(model, test.track, test.status);
			map.state->track = test.track;
			map.record.vehstatus = test.status;
			CHECK(openttd_rust_train_current_max_speed(handle, &map.train, &map.shared) == test.speed);
		}
	}
}
