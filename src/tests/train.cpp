/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file train.cpp Train reservation's native assertion policy. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "fixture_map.hpp"
#include "../rust/movement_ffi.h"
#include "../rust/movement_table.h"
#include "../rust/train_ffi.h"
#include "../rust/train_state_ffi.h"
#include "../rust/train_reservation_ffi.h"
#include "../rust/services_assert.h"
#include "../rust/shared_services_table.h"
#include "../rust/vehicle_record_ffi.h"
#include "../rust/vehicle_services_table.h"
#include "../rail_map.h"
#include "../track_type.h"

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
	/* The defaults of every table stand for the services the original must not reach. */
	OpenTTDFixtureMap map{6, 4096};
	map.base[23].type = MP_RAILWAY << 4;
	map.base[23].m5 = to_underlying(RailTileType::Depot) << 6 | DIAGDIR_SW; // Facing away from the train.
	OpenTTDSharedServices shared{};
	OpenTTDVehicleServices vehicle{};
	OpenTTDMovementServices movement{};
	OpenTTDTrainServices train{};
	shared.map = &map.statics;
	shared.movement = &movement;
	movement.shared = &shared;
	movement.vehicle = &vehicle;
	train.vehicle = &vehicle;
	const std::unique_ptr<OpenTTDVehicle, decltype(&openttd_rust_vehicle_record_delete)> record{openttd_rust_vehicle_record_new(nullptr, VEH_TRAIN), openttd_rust_vehicle_record_delete};
	record->tile = 23;
	record->direction = DIR_NE;
	record->train->track = TRACK_BIT_X;
	for (bool front : {false, true}) {
		CAPTURE(front);
		record->subtype = front ? 1 : 0;
		_reservation_assert_failures = 0;
		/* A null table replaces only the failure entry. */
		openttd_rust_assert_bind([](const char *, size_t, const char *, size_t, uint32_t) noexcept { ++_reservation_assert_failures; }, nullptr);
		openttd_rust_train_reservation_free({record.get(), record->train}, &train, &shared);
		openttd_rust_assert_bind(RustAssertFailed, &GetRustSharedServices());
		CHECK(_reservation_assert_failures == unsigned(_reservation_asserts && !front));
	}
}
