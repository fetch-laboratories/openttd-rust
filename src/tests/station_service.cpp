/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_service.cpp Canonical owner lifetime and cross-language layouts. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "mock_environment.h"
#include "../../tools/simulation/session-fixture.hpp"
#include "../rust/station_service_ffi.h"
#include "../rust/station_service_table.h"
#include "../rust/station_loading_table.h"
#include "../rust/cargo_payment_table.h"
#include "../rust/linkgraph_schedule_table.h"
#include "../engine_type.h"
#include "../rust/vehicle_visits_ffi.h"
#include "../rust/vehicle_record_ffi.h"
#include "../rust/newgrf_loading_table.h"
#include "../table/strings.h"
#include "../rust/station_resolver_ffi.h"
#include "../rust/station_resolver_table.h"
#include "../rust/orders_table.h"
#include "../base_consist.h"
#include "../station_base.h"
#include "../vehicle_base.h"
#include "../economy_base.h"
#include "../newgrf_station.h"
#include "../newgrf_roadstop.h"
#include "../newgrf_airport.h"
#include "../newgrf_object.h"
#include "../linkgraph/linkgraph.h"
#include "../station_func.h"
#include "../waypoint_base.h"
#include "../timer/timer_game_tick.h"
#include "../openttd.h"
#include <thread>
#include "abi_layout.hpp"
#include "../rust/services_ffi.h"
#include "../rust/shared_services_table.h"
#include "../rust/vehicle_services_table.h"


TEST_CASE("NewGRF station classes - canonical order, reassignment and first membership")
{
	StationClass::Reset();
	std::thread writer([] { StationClass::Allocate('THRD'); });
	writer.join();
	bool observed = false;
	std::thread reader([&] { observed = StationClass::GetClassCount() == 3 && StationClass::Allocate('THRD') == static_cast<StationClassID>(2); });
	reader.join();
	CHECK(observed);
	StationClass::Reset();
	CHECK(StationClass::GetClassCount() == 2);
	CHECK(StationClass::GetUIClassCount() == 2);
	CHECK(StationClass::Get(STAT_CLASS_DFLT)->GetSpec(0) == nullptr);
	CHECK(StationClass::Get(STAT_CLASS_WAYP)->GetSpecCount() == 1);
	const auto first = StationClass::Allocate('TST1');
	const auto second = StationClass::Allocate('TST2');
	CHECK(StationClass::Allocate('TST1') == first);
	StationSpec a{}, b{};
	a.class_index = first;
	a.grf_prop.grfid = 123;
	a.grf_prop.local_id = 7;
	b = a;
	StationClass::Assign(&a);
	StationClass::Assign(&b);
	CHECK(a.index == 0);
	CHECK(b.index == 1);
	CHECK(StationClass::GetByGrf(123, 7) == &a);
	a.class_index = second;
	StationClass::Assign(&a);
	CHECK(StationClass::GetByGrf(123, 7) == &a);
	CHECK(StationClass::Get(first)->GetSpecCount() == 2);
	CHECK(StationClass::Get(second)->GetUISpecCount() == 1);
	CHECK(StationClass::Get(second)->GetSpec(1) == nullptr);
	CHECK(StationClass::Get(first)->Specs()[1] == &b);
	CHECK(StationClass::Classes()[2].global_id == 'TST1');
	CHECK(IsWaypointClass(*StationClass::Get(StationClass::Allocate(0xFF000001))));
	StationClass::Reset();
}

template <typename Class, typename Reset>
static void CheckClassDefaults(Reset reset, std::initializer_list<std::pair<uint32_t, StringID>> expected, bool insert_empty)
{
	Class::Allocate('TST1');
	reset();
	CHECK(Class::GetClassCount() == expected.size());
	CHECK(Class::GetUIClassCount() == (insert_empty ? expected.size() : 0));
	size_t index = 0;
	for (const auto &[label, name] : expected) {
		const auto *cls = Class::Get(static_cast<typename Class::index_type>(index++));
		CHECK(cls->global_id == label);
		CHECK(cls->name == name);
		CHECK(cls->GetSpecCount() == (insert_empty ? 1 : 0));
		CHECK(cls->GetSpec(0) == nullptr);
	}
}

TEST_CASE("NewGRF classes - direct loader resets preserve original defaults")
{
	StationClass::Reset();
	RoadStopClass::Reset();
	AirportClass::Reset();
	ObjectClass::Reset();
	CheckClassDefaults<StationClass>(openttd_rust_station_class_reset,
		{{STATION_CLASS_LABEL_DEFAULT, STR_STATION_CLASS_DFLT}, {STATION_CLASS_LABEL_WAYPOINT, STR_STATION_CLASS_WAYP}}, true);
	CheckClassDefaults<RoadStopClass>(openttd_rust_roadstop_class_reset,
		{{ROADSTOP_CLASS_LABEL_DEFAULT, STR_STATION_CLASS_DFLT}, {ROADSTOP_CLASS_LABEL_WAYPOINT, STR_STATION_CLASS_WAYP}}, true);
	CheckClassDefaults<AirportClass>(openttd_rust_airport_class_reset,
		{{'SMAL', STR_AIRPORT_CLASS_SMALL}, {'LARG', STR_AIRPORT_CLASS_LARGE}, {'HUB_', STR_AIRPORT_CLASS_HUB}, {'HELI', STR_AIRPORT_CLASS_HELIPORTS}}, false);
	CheckClassDefaults<ObjectClass>(openttd_rust_object_class_reset,
		{{'LTHS', STR_OBJECT_CLASS_LTHS}, {'TRNS', STR_OBJECT_CLASS_TRNS}}, false);
}

TEST_CASE("Station service - scalar ABI layouts")
{
	ABI_LAYOUT_CHECK;
#include "abi-layout-station_service.inc"
#include "abi-layout-linkgraph_schedule.inc"
}
