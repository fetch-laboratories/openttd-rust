/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file orders.cpp Typed order storage lifetime and native ABI agreement. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../order_base.h"
#include "../base_station_base.h"
#include "../timer/timer_game_economy.h"
#include "../rust/services_ffi.h"
#include "../rust/shared_services_table.h"
#include "../rust/station_service_ffi.h"
#include "../rust/station_service_table.h"
#include "../rust/orders_ffi.h"
#include "../rust/orders_table.h"
#include "../rust/station_catchment_ffi.h"
#include "../rust/vehicle_maintenance_ffi.h"
#include "../ground_vehicle.hpp"
#include "../timer/timer_game_tick.h"
#include "../vehicle_base.h"
#include "../rust/command_services.h"
#include "../rust/station_command_ffi.h"
#include "../rust/station_command_table.h"
#include "../rust/vehicle_ffi.h"
#include "../rust/vehicle_services_table.h"
#include "../rust/vehicle_record_ffi.h"
#include "../company_func.h"
#include "../core/backup_type.hpp"
#include "../strings_func.h"
#include "../table/strings.h"
#include "../command_func.h"
#include "../order_cmd.h"
#include "../timetable_cmd.h"
#include "../rust/command_post_table.h"
#include "../rust/vehicle_refit_ffi.h"
#include "../../tools/simulation/command-fixture.hpp"
extern "C" {
OpenTTDOrderListRecord *openttd_test_order_list_new(OpenTTDVehicle *);
void openttd_test_order_list_delete(OpenTTDOrderListRecord *);
OpenTTDBaseStation *openttd_test_station_new_at(uint16_t index, uint32_t tile);
void openttd_test_station_delete(OpenTTDBaseStation *);
}
namespace {
/* A live road vehicle in `_vehicle_pool` with its order list, built and
 * retired as `vehicle_scheduler.cpp` builds its vehicles. */
struct LiveOrdersVehicle {
	Vehicle *v;
	LiveOrdersVehicle()
	{
		REQUIRE(Vehicle::CanAllocateItem());
		REQUIRE(OrderList::CanAllocateItem());
		this->v = new Vehicle(VEH_ROAD);
		SetBit(this->v->Record().subtype, GVSF_FRONT);
		this->v->Record().owner = CompanyID(0).base();
		this->v->SetOrderList(static_cast<OrderList *>(openttd_test_order_list_new(this->v->record)));
	}
	~LiveOrdersVehicle()
	{
		openttd_test_order_list_delete(this->v->GetOrderList());
		this->v->SetOrderList(nullptr);
		/* A road vehicle's deletion updates its company, and company 0 does not exist here. */
		this->v->SetType(VEH_EFFECT);
		openttd_rust_vehicle_delete(this->v->record, &GetRustVehicleServices());
	}
	VehicleID Id() const { return this->v->index; }
};
}
TEST_CASE("Orders timetable - signed native economy dates cross into Rust")
{
	const auto saved_date = TimerGameEconomy::date;
	const auto saved_fraction = TimerGameEconomy::date_fract;
	TimerGameEconomy::date_fract = 0;
	LiveOrdersVehicle fixture;
	AutoRestoreBackup<CompanyID> actor(_current_company, CompanyID(0));
	struct Case { int32_t date; uint64_t days; bool valid; };
	const int32_t max_date = EconomyTime::MAX_DATE.base();
	for (const Case test : {Case{INT32_MIN, 0, false}, Case{-1, 1, true}, Case{0, 0, true}, Case{max_date, 0, true}, Case{max_date, 1, false}, Case{INT32_MAX, 0, false}, Case{INT32_MAX, 1, false}}) {
		CAPTURE(test.date, test.days);
		TimerGameEconomy::date = TimerGameEconomy::Date{test.date};
		const uint64_t tick = TimerGameTick::counter + test.days * Ticks::DAY_TICKS;
		const CommandCost result = CommandProc<CMD_SET_TIMETABLE_START>::Run({}, fixture.Id(), false, tick);
		CHECK(result.Failed() == !test.valid);
		if (!test.valid) CHECK(result.GetErrorMessage() == INVALID_STRING_ID);
	}
	TimerGameEconomy::date = saved_date;
	TimerGameEconomy::date_fract = saved_fraction;
}
namespace {
/* A water company's station at index 0 in `STATION_POOL` for the destination arm's lookup. */
struct DestinationStub {
	OpenTTDBaseStation *station;
	DestinationStub() : station(openttd_test_station_new_at(0, 0))
	{
		this->station->owner = OWNER_WATER;
	}
	~DestinationStub() { openttd_test_station_delete(this->station); }
};
}
TEST_CASE("Orders ownership - early validation and complete native error storage")
{
	LiveOrdersVehicle fixture;
	AutoRestoreBackup<CompanyID> actor(_current_company, CompanyID(0));
	AutoRestoreBackup<CompanyID> observer(_local_company, CompanyID(0));
	Order order; openttd_rust_order_station(&order, StationID(0).base());
	ClrBit(fixture.v->Record().subtype, GVSF_FRONT);
	/* An unused pool index, then a vehicle that is not primary. */
	const VehicleID unused{fixture.Id().base() + 1};
	REQUIRE(!Vehicle::IsValidID(unused));
	for (VehicleID veh : {unused, fixture.Id()}) {
		const CommandCost result = CommandProc<CMD_INSERT_ORDER>::Run({}, veh, 0, order);
		CHECK(result.GetErrorMessage() == INVALID_STRING_ID);
		CHECK(result.Failed());
	}
	SetBit(fixture.v->Record().subtype, GVSF_FRONT);
	for (CompanyID local : {CompanyID(0), COMPANY_SPECTATOR}) {
		_local_company = local;
		for (bool destination : {false, true}) {
			fixture.v->Record().owner = destination ? 0 : OWNER_NONE.base();
			std::optional<DestinationStub> destination_stub;
			if (destination) destination_stub.emplace();
			for (bool timetable : {false, true}) {
				if (timetable && destination) continue;
				CommandCost result = timetable ? CommandProc<CMD_SET_TIMETABLE_START>::Run({}, fixture.Id(), false, 0) : CommandProc<CMD_INSERT_ORDER>::Run({}, fixture.Id(), 0, order);
				CHECK(result.Failed());
				Owner owner = destination ? OWNER_WATER : OWNER_NONE;
				CHECK(result.GetErrorMessage() == STR_ERROR_OWNED_BY);
				CHECK(result.GetErrorOwner() == (local == 0 ? owner : INVALID_OWNER));
				CHECK(result.GetEncodedMessage() == (local == 0 ? GetEncodedString(STR_ERROR_OWNED_BY, STR_COMPANY_SOMEONE, std::monostate{}) : EncodedString{}));
			}
		}
	}
}
