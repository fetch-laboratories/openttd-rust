/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file orders-console.cpp Identical native command adapter for the orders scenarios. */
#include "stdafx.h"
#include "vehicle-record-fixture.hpp"
#include "console_internal.h"
#include "command_func.h"
#include "company_func.h"
#include "core/backup_type.hpp"
#include "depot-sign-fixture.hpp"
#include "gfx_func.h"
#include "network/network.h"
#include "openttd.h"
#include "order_backup.h"
#include "order_cmd.h"
#include "order_func.h"
#ifdef WITH_RUST
#include "rust/orders_ffi.h"
#include "rust/cargo_storage_ffi.h"
#include "rust/pool_ffi.h"
#endif
#include "saveload/saveload.h"
#include "timetable_cmd.h"
#include "cargo_type.h"
#include "depot_map.h"
#include "rail_map.h"
#include "vehicle_cmd.h"
#include "vehicle_func.h"
#include "roadveh.h"
#include "station_base.h"
#include "cargo-pool-fixture.hpp"

static size_t BackupCount()
{
#ifdef WITH_RUST
	return openttd_rust_pool_descriptor(openttd_rust_order_backup_pool())->items;
#else
	return OrderBackup::GetNumItems();
#endif
}

static void CheckCommand(const char *name, const CommandCost &cost)
{
	fmt::print(stderr, "ORDERS command {} {}\n", name, cost.Succeeded());
	if (cost.Failed()) { fmt::print(stderr, "ORDERS failure {} {}\n", name, cost.GetErrorMessage()); std::abort(); }
}

static void State(const char *name, const Vehicle *v)
{
	fmt::print(stderr, "ORDERS state {} {} {} {} {} {} {} {} {} {} {}\n", name, v->index.base(), v->GetNumOrders(), FIXTURE_GET(v, OrderList, orders) == nullptr ? 0 : FIXTURE_GET(v, OrderList, orders)->GetNumVehicles(), FIXTURE_CONSIST(v, cur_real_order_index), FIXTURE_CONSIST(v, cur_implicit_order_index), FIXTURE_CONSIST(v, round_trip_time), FIXTURE_CONSIST(v, depot_unbunching_last_departure), FIXTURE_CONSIST(v, depot_unbunching_next_departure), FIXTURE_CONSIST(v, timetable_start), FIXTURE_CONSIST(v, lateness_counter));
}

static void ReservedDeparture()
{
	/* The committed save has no reservations. Add seven ordinary station cargo
	 * units, reserve them through the real cargo list, then leave by SkipToOrder. */
	bool reservation = false;
	for (Vehicle *u : Vehicle::Iterate()) {
		if (!u->IsPrimaryVehicle() || !FIXTURE_GET(u, CurrentOrder, current_order).IsType(OT_LOADING) || FIXTURE_FIELD(u, cargo_cap) < FIXTURE_GET(u, Cargo, cargo).TotalCount() + 7) continue;
		Station *st = Station::Get(FIXTURE_GET(u, LastStationVisited, last_station_visited));
		auto &&cargo = FIXTURE_NEW_CARGO(st, FIXTURE_FIELD(u, cargo_type));
		if (!FixtureCanAllocatePackets()) std::abort();
		cargo.Append(FixtureNewPacket(7, 3, st->index, FIXTURE_FIELD(st, xy), Money(133)), StationID::Invalid());
		const std::array<StationID, 1> next{StationID::Invalid()};
#ifdef WITH_RUST
		/* StationCargoList::Reserve and VehicleCargoList::ActionCount, whose bodies are Rust's. */
		static_assert(sizeof(StationID) == sizeof(uint16_t));
		uint amount = openttd_rust_station_cargo_list_reserve(cargo.RustOwner(), CargoStorageServices(), 7, FIXTURE_GET(u, Cargo, cargo).RustOwner(), reinterpret_cast<const uint16_t *>(next.data()), next.size(), FIXTURE_GET(u, Tile, tile).base());
		auto loading = [u]() { return openttd_rust_cargo_list_action_count(FIXTURE_GET(u, Cargo, cargo).RustOwner(), VehicleCargoList::MTA_LOAD); };
#else
		uint amount = cargo.Reserve(7, &u->cargo, next, FIXTURE_GET(u, Tile, tile));
		auto loading = [u]() { return FIXTURE_GET(u, Cargo, cargo).ActionCount(VehicleCargoList::MTA_LOAD); };
#endif
		uint waiting = cargo.AvailableCount(), reserved = cargo.ReservedCount();
		uint load = loading();
		CheckCommand("reserved-skip", Command<CMD_SKIP_TO_ORDER>::Do(DoCommandFlag::Execute, u->index, FIXTURE_GET(u, OrderList, orders)->GetNext(FIXTURE_CONSIST(u, cur_implicit_order_index))));
		reservation = amount == 7 && load == 7 && loading() == 0;
		fmt::print(stderr, "VISITS reservation {} {} {} {} {}\n", u->index, amount, reservation, cargo.ReservedCount() + 7 == reserved, cargo.AvailableCount() == waiting + 7);
		break;
	}
	if (!reservation) std::abort();
}

static bool VisitsScenario(std::span<std::string_view> args)
{
	if (args[1] == "visits-reserved") {
		Backup<CompanyID> company(_current_company, CompanyID::Begin());
		ReservedDeparture(); company.Restore();
		return true;
	}
	if (args[1] != "visits") return false;
	/* Declared inputs on padhattan-ridge-2000's running fleet (vehicle/visits.rs): each order
	 * change is an ordinary command, checked against the vehicle it expects. */
	auto vehicle = [](uint16_t index, VehicleType type) {
		Vehicle *u = Vehicle::GetIfValid(VehicleID(index));
		if (u == nullptr || FIXTURE_GET(u, Type, type) != type || !u->IsPrimaryVehicle()) std::abort();
		return u;
	};
	Backup<CompanyID> company(_current_company, CompanyID::Begin());
	auto station = [&](Vehicle *u, VehicleOrderID index, uint16_t destination) {
		Order order;
		order.MakeGoToStation(StationID(destination));
		order.SetStopLocation(OrderStopLocation::FarEnd);
		CheckCommand("visit-station", Command<CMD_INSERT_ORDER>::Do(DoCommandFlag::Execute, u->index, index, order));
	};
	/* Refit to goods at the first stop: a new goods graph, then joining 20, with
	 * aircraft mail narrowing and the refit reset at the next station. */
	Vehicle *refit = vehicle(44, VEH_AIRCRAFT);
	CheckCommand("refit", Command<CMD_ORDER_REFIT>::Do(DoCommandFlag::Execute, refit->index, 0, 5));
	/* Autorefit at the second stop predicts every refittable cargo. */
	Vehicle *autorefit = vehicle(30, VEH_AIRCRAFT);
	CheckCommand("autorefit", Command<CMD_ORDER_REFIT>::Do(DoCommandFlag::Execute, autorefit->index, 1, CARGO_AUTO_REFIT));
	/* A conditional load-percentage branch back to the first stop. */
	Vehicle *conditional = vehicle(18, VEH_ROAD);
	Order branch;
	branch.MakeConditional(0);
	CheckCommand("conditional", Command<CMD_INSERT_ORDER>::Do(DoCommandFlag::Execute, conditional->index, 1, branch));
	CheckCommand("condition", Command<CMD_MODIFY_ORDER>::Do(DoCommandFlag::Execute, conditional->index, 1, MOF_COND_VARIABLE, to_underlying(OrderConditionVariable::LoadPercentage)));
	CheckCommand("comparator", Command<CMD_MODIFY_ORDER>::Do(DoCommandFlag::Execute, conditional->index, 1, MOF_COND_COMPARATOR, to_underlying(OrderConditionComparator::LessThan)));
	CheckCommand("value", Command<CMD_MODIFY_ORDER>::Do(DoCommandFlag::Execute, conditional->index, 1, MOF_COND_VALUE, 50));
	/* Full load against a short timetabled round trip. */
	Vehicle *full = vehicle(2, VEH_SHIP);
	if (full->GetOrder(0)->GetLoadType() != OrderLoadType::FullLoadAny) CheckCommand("full-load", Command<CMD_MODIFY_ORDER>::Do(DoCommandFlag::Execute, full->index, 0, MOF_LOAD, to_underlying(OrderLoadType::FullLoadAny)));
	for (VehicleOrderID index = 0; index < 2; ++index) {
		CheckCommand("full-wait", Command<CMD_CHANGE_TIMETABLE>::Do(DoCommandFlag::Execute, full->index, index, MTF_WAIT_TIME, 30));
		CheckCommand("full-travel", Command<CMD_CHANGE_TIMETABLE>::Do(DoCommandFlag::Execute, full->index, index, MTF_TRAVEL_TIME, 30));
	}
	/* Merge goods {4,6,13} with the smaller {10,12}, then the smaller passenger
	 * ship graph {24,25} into {0,1,16}. */
	station(vehicle(7, VEH_ROAD), 2, 12);
	station(vehicle(42, VEH_SHIP), 4, 1);
	/* Stopped buses whose next hop leaves their graph: their link goes stale and
	 * the station tick's refresh may not merge. */
	for (uint16_t index : {3, 4}) {
		Vehicle *bus = vehicle(index, VEH_ROAD);
		station(bus, 2, 8);
		CheckCommand("stop", Command<CMD_START_STOP_VEHICLE>::Do(DoCommandFlag::Execute, bus->index, false));
	}
	/* Depot orders at the depot nearest each first stop: a paid refit, a free one
	 * (a bus cannot carry mail, so no part changes) and a halt. */
	auto depot = [&](Vehicle *u, VehicleOrderID index, OrderDepotActionFlags action, CargoType cargo) {
		TileIndex from = FIXTURE_FIELD(Station::Get(u->GetOrder(0)->GetDestination().ToStationID()), xy);
		const Depot *best = nullptr;
		for (const Depot *d : FixtureDepots()) {
			if (GetTileOwner(d->xy) != FIXTURE_GET(u, Owner, owner) || !(FIXTURE_GET(u, Type, type) == VEH_TRAIN ? IsRailDepotTile(d->xy) : IsRoadDepotTile(d->xy))) continue;
			if (best == nullptr || DistanceManhattan(from, d->xy) < DistanceManhattan(from, best->xy)) best = d;
		}
		if (best == nullptr) std::abort();
		Order order;
		order.MakeGoToDepot(best->index, OrderDepotTypeFlag::PartOfOrders, {}, action, CARGO_NO_REFIT);
		CheckCommand("visit-depot", Command<CMD_INSERT_ORDER>::Do(DoCommandFlag::Execute, u->index, index, order));
		if (cargo != CARGO_NO_REFIT) CheckCommand("depot-refit", Command<CMD_ORDER_REFIT>::Do(DoCommandFlag::Execute, u->index, index, cargo));
	};
	depot(vehicle(37, VEH_TRAIN), 1, {}, 0);
	depot(vehicle(13, VEH_ROAD), 1, {}, 2);
	depot(vehicle(26, VEH_ROAD), 1, OrderDepotActionFlag::Halt, CARGO_NO_REFIT);
	/* Unload without loading: the bus leaves empty. */
	Vehicle *empty = vehicle(11, VEH_ROAD);
	CheckCommand("unload", Command<CMD_MODIFY_ORDER>::Do(DoCommandFlag::Execute, empty->index, 0, MOF_UNLOAD, to_underlying(OrderUnloadType::Unload)));
	CheckCommand("no-load", Command<CMD_MODIFY_ORDER>::Do(DoCommandFlag::Execute, empty->index, 0, MOF_LOAD, to_underlying(OrderLoadType::NoLoad)));
	/* Skipping a loading order returns any pre-existing reserved cargo. */
	size_t reserved = 0;
	for (Vehicle *u : Vehicle::Iterate()) {
		if (!u->IsPrimaryVehicle() || !FIXTURE_GET(u, CurrentOrder, current_order).IsType(OT_LOADING)) continue;
		bool any = false;
#ifdef WITH_RUST
		for (const Vehicle *part = u; part != nullptr; part = part->Next()) any |= openttd_rust_cargo_list_action_count(FIXTURE_GET(part, Cargo, cargo).RustOwner(), VehicleCargoList::MTA_LOAD) > 0;
#else
		for (const Vehicle *part = u; part != nullptr; part = part->Next()) any |= FIXTURE_GET(part, Cargo, cargo).ActionCount(VehicleCargoList::MTA_LOAD) > 0;
#endif
		if (!any) continue;
		CheckCommand("skip", Command<CMD_SKIP_TO_ORDER>::Do(DoCommandFlag::Execute, u->index, FIXTURE_GET(u, OrderList, orders)->GetNext(FIXTURE_CONSIST(u, cur_implicit_order_index))));
		++reserved;
	}
	fmt::print(stderr, "VISITS setup {} {} {} {}\n", refit->GetNumOrders(), conditional->GetNumOrders(), FIXTURE_GET(full, OrderList, orders)->GetTotalDuration(), reserved);
	company.Restore();
	return true;
}

static bool OrdersScenario(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	if (args[1].starts_with("visits")) return VisitsScenario(args);
	Vehicle *v = Vehicle::Get(VehicleID(126));
	Backup<CompanyID> company(_current_company, FIXTURE_GET(v, Owner, owner));
	if (args[1] == "restore") {
		fmt::print(stderr, "ORDERS backups before {}\n", BackupCount());
		CheckCommand("clear-for-restore", Command<CMD_DELETE_ORDER>::Do(DoCommandFlag::Execute, v->index, VehicleOrderID(255)));
		bool shared = args.size() == 3 && args[2] == "shared";
		OrderBackup::Restore(v, shared ? 102 : 101);
		State(shared ? "shared-restored" : "unique-restored", v);
		fmt::print(stderr, "ORDERS backups after {}\n", BackupCount());
		company.Restore();
		return true;
	}
	if (args[1] == "inspect") {
		fmt::print(stderr, "ORDERS backups offline {}\n", BackupCount());
		State("reload", v);
		company.Restore();
		return true;
	}
	if (args[1] == "implicit-wrap") {
		Order station;
		for (const Order &order : v->Orders()) if (order.IsType(OT_GOTO_STATION)) { station = order; break; }
		if (!station.IsType(OT_GOTO_STATION)) std::abort();
		CheckCommand("implicit-clear", Command<CMD_DELETE_ORDER>::Do(DoCommandFlag::Execute, v->index, VehicleOrderID(255)));
		if (!OrderList::CanAllocateItem()) std::abort();
		Order implicit;
		implicit.MakeImplicit(station.GetDestination().ToStationID());
		InsertOrder(v, Order(implicit), 0);
		InsertOrder(v, Order(station), 1);
		InsertOrder(v, Order(implicit), 2);
		FIXTURE_CONSIST(v, cur_implicit_order_index) = 2;
		FIXTURE_CONSIST(v, cur_real_order_index) = 1;
		ClrBit(v->GetGroundVehicleFlags(), GVF_SUPPRESS_IMPLICIT_ORDERS);
		v->DeleteUnreachedImplicitOrders();
		State("implicit-wrap", v);
		company.Restore();
		return true;
	}
	if (args[1] == "oversized") {
		Order station;
		for (const Order &order : v->Orders()) if (order.IsType(OT_GOTO_STATION)) { station = order; break; }
		if (!station.IsType(OT_GOTO_STATION)) std::abort();
		CheckCommand("oversized-clear", Command<CMD_DELETE_ORDER>::Do(DoCommandFlag::Execute, v->index, VehicleOrderID(255)));
		if (!OrderList::CanAllocateItem()) std::abort();
		/* SlOrders accepts more than 255 stored orders. GetNumOrders narrows,
		 * while GetOrderDistance indexes the full span. Supply that live
		 * post-load shape through the same native storage API. */
		FIXTURE_SET(v, OrderList, orders, new OrderList(v));
		for (size_t index = 0; index < 300; ++index) FIXTURE_GET(v, OrderList, orders)->InsertOrderAt(Order(station), 255);
		Order conditional;
		conditional.MakeConditional(200);
		conditional.SetConditionVariable(OrderConditionVariable::Unconditionally);
		v->Orders()[0] = conditional;
		fmt::print(stderr, "ORDERS oversized {} {}\n", v->Orders().size(), GetOrderDistance(1, 0, v));
		company.Restore();
		return true;
	}
	if (args[1] == "setup") {
		if (!v->IsInDepot()) std::abort();
		/* Retain the player's legal station destinations before detaching the list. */
		std::vector<Order> stations;
		for (const Order &order : v->Orders()) if (order.IsType(OT_GOTO_STATION)) stations.emplace_back(order);
		if (stations.size() < 2) std::abort();
		CheckCommand("clear", Command<CMD_DELETE_ORDER>::Do(DoCommandFlag::Execute, v->index, VehicleOrderID(255)));
		for (uint8_t index = 0; index < 2; ++index) {
			Order order;
			order.MakeGoToStation(stations[index].GetDestination().ToStationID());
			order.SetStopLocation(OrderStopLocation::FarEnd);
			CheckCommand("insert", Command<CMD_INSERT_ORDER>::Do(DoCommandFlag::Execute, v->index, index, order));
			CheckCommand("wait", Command<CMD_CHANGE_TIMETABLE>::Do(DoCommandFlag::Execute, v->index, index, MTF_WAIT_TIME, 43 + index));
			CheckCommand("travel", Command<CMD_CHANGE_TIMETABLE>::Do(DoCommandFlag::Execute, v->index, index, MTF_TRAVEL_TIME, 74 + index));
		}
		CheckCommand("bulk", Command<CMD_BULK_CHANGE_TIMETABLE>::Do(DoCommandFlag::Execute, v->index, MTF_TRAVEL_TIME, 148));
		CheckCommand("autofill", Command<CMD_AUTOFILL_TIMETABLE>::Do(DoCommandFlag::Execute, v->index, true, true));
		CheckCommand("autofill-off", Command<CMD_AUTOFILL_TIMETABLE>::Do(DoCommandFlag::Execute, v->index, false, false));
		CheckCommand("start", Command<CMD_SET_TIMETABLE_START>::Do(DoCommandFlag::Execute, v->index, false, TimerGameTick::counter + 100));
		OrderBackup::Backup(v, 101);
		auto [cost, peer_id] = Command<CMD_CLONE_VEHICLE>::Do(DoCommandFlag::Execute, FIXTURE_GET(v, Tile, tile), v->index, true);
		CheckCommand("clone", cost);
		Vehicle *peer = Vehicle::Get(peer_id);
		CheckCommand("group-start", Command<CMD_SET_TIMETABLE_START>::Do(DoCommandFlag::Execute, v->index, true, TimerGameTick::counter + 200));
		CheckCommand("on-time", Command<CMD_SET_VEHICLE_ON_TIME>::Do(DoCommandFlag::Execute, v->index, true));
		const Depot *depot = nullptr;
		for (Depot *candidate : FixtureDepots()) if (candidate->xy == FIXTURE_GET(v, Tile, tile)) depot = candidate;
		if (depot == nullptr) std::abort();
		Order order;
		order.MakeGoToDepot(depot->index, OrderDepotTypeFlag::PartOfOrders, {}, OrderDepotActionFlag::Unbunch, CARGO_NO_REFIT);
		CheckCommand("unbunch", Command<CMD_INSERT_ORDER>::Do(DoCommandFlag::Execute, v->index, 2, order));
		/* Declared typed inputs: both real depot peers have initialized trip samples. */
		FIXTURE_CONSIST(v, round_trip_time) = 4000;
		FIXTURE_CONSIST(peer, round_trip_time) = 6000;
		FIXTURE_CONSIST(v, depot_unbunching_last_departure) = TimerGameTick::counter - 3000;
		FIXTURE_CONSIST(v, cur_real_order_index) = FIXTURE_CONSIST(v, cur_implicit_order_index) = 2;
		FIXTURE_GET(v, CurrentOrder, current_order) = *v->GetOrder(2);
		FIXTURE_SET(v, DestTile, dest_tile, FIXTURE_GET(v, Tile, tile));
		FIXTURE_SET(v, VehStatus, vehstatus, FIXTURE_GET(v, VehStatus, vehstatus).Reset(VehState::Stopped));
		FIXTURE_SET(peer, VehStatus, vehstatus, FIXTURE_GET(peer, VehStatus, vehstatus).Reset(VehState::Stopped));
		VehicleEnterDepot(v);
		FIXTURE_SET(v, VehStatus, vehstatus, FIXTURE_GET(v, VehStatus, vehstatus).Reset(VehState::Stopped));
#ifdef WITH_RUST
		/* Vehicle::LeaveUnbunchingDepot, whose body is Rust's. */
		openttd_rust_leave_unbunching(v->record);
#else
		v->LeaveUnbunchingDepot();
#endif
		fmt::print(stderr, "ORDERS waiting {} {}\n", v->IsWaitingForUnbunching(), peer->IsWaitingForUnbunching());
		State("departure", v);
		State("peer", peer);
		FIXTURE_SET(v, VehStatus, vehstatus, FIXTURE_GET(v, VehStatus, vehstatus).Set(VehState::Stopped));
		FIXTURE_SET(peer, VehStatus, vehstatus, FIXTURE_GET(peer, VehStatus, vehstatus).Set(VehState::Stopped));
		OrderBackup::Backup(v, 102);
		fmt::print(stderr, "ORDERS backups captured {}\n", BackupCount());
		{
			/* Closing the depot window clears the user's backup though the game is paused and Shift is
			 * held, where an ordinary Post would only estimate the command. */
			OrderBackup::Backup(v, CLIENT_ID_SERVER);
			size_t before = BackupCount();
			AutoRestoreBackup<CompanyID> company(_current_company, _local_company);
			AutoRestoreBackup<PauseModes> pause(_pause_mode, PauseModes{PauseMode::Normal});
			AutoRestoreBackup<bool> shift(_shift_pressed, true);
			OrderBackup::Reset(FIXTURE_GET(v, Tile, tile));
			fmt::print(stderr, "ORDERS backups gui {} {}\n", before, BackupCount());
		}
		if (args.size() >= 3) {
			bool shared = args.size() == 4 && args[3] == "shared";
			bool multi = args.size() == 4 && args[3] == "multi";
			/* Exercise each serialized form at index zero: the pinned original's
			 * value-initialized load constructor loses nonzero pool indices. */
			if (shared) {
				OrderBackup::ResetOfUser(INVALID_TILE, 101);
				OrderBackup::ResetOfUser(INVALID_TILE, 102);
				OrderBackup::Backup(v, 102);
			} else if (!multi) {
				OrderBackup::ResetOfUser(INVALID_TILE, 102);
			}
			fmt::print(stderr, "ORDERS backups serialized {} {}\n", multi ? "multi" : shared ? "shared" : "unique", BackupCount());
			Backup<bool> networking(_networking, true);
			Backup<bool> server(_network_server, true);
			if (SaveOrLoad(args[2], SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) != SL_OK) std::abort();
			server.Restore();
			networking.Restore();
		}
	} else if (args[1] == "active") {
		CheckCommand("remove-unbunch", Command<CMD_DELETE_ORDER>::Do(DoCommandFlag::Execute, v->index, 2));
		Order conditional;
		conditional.MakeConditional(1);
		conditional.SetConditionVariable(OrderConditionVariable::Unconditionally);
		CheckCommand("conditional", Command<CMD_INSERT_ORDER>::Do(DoCommandFlag::Execute, v->index, 0, conditional));
		Order implicit;
		implicit.MakeImplicit(v->GetOrder(1)->GetDestination().ToStationID());
		InsertOrder(v, std::move(implicit), 1);
		FIXTURE_CONSIST(v, cur_real_order_index) = FIXTURE_CONSIST(v, cur_implicit_order_index) = 0;
		FIXTURE_GET(v, CurrentOrder, current_order).Free();
		FIXTURE_SET(v, VehStatus, vehstatus, FIXTURE_GET(v, VehStatus, vehstatus).Reset(VehState::Stopped));
		ProcessOrders(v);
		FIXTURE_SET(v, VehStatus, vehstatus, FIXTURE_GET(v, VehStatus, vehstatus).Set(VehState::Stopped));
		State("conditional-active", v);
		fmt::print(stderr, "ORDERS active {} {} {}\n", v->GetOrder(0)->GetType(), v->GetOrder(1)->GetType(), FIXTURE_GET(v, CurrentOrder, current_order).GetType());
	}
	company.Restore();
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("orders_scenario", OrdersScenario);
}

/** The two globals of a client, while a savegame is converted for one. */
struct OrdersClient {
	Backup<bool> networking{_networking, true};
	Backup<bool> server{_network_server, false};
	size_t before = BackupCount();
	void Finish()
	{
		fmt::print(stderr, "ORDERS client-fixups {} {}\n", this->before, BackupCount());
		this->server.Restore();
		this->networking.Restore();
	}
};

#ifdef WITH_RUST
extern "C" void openttd_test_observe_after_load(void (*observer)(uint8_t entering));
static std::optional<OrdersClient> _orders_client;
[[maybe_unused]] static const bool _orders_observing = [] {
	if (std::getenv("OPENTTD_ORDERS_CLIENT") == nullptr) return false;
	openttd_test_observe_after_load([](uint8_t entering) {
		if (entering != 0) {
			_orders_client.emplace();
		} else {
			_orders_client->Finish();
			_orders_client.reset();
		}
	});
	return true;
}();
#else
extern "C" bool __real__Z13AfterLoadGamev();
extern "C" bool __wrap__Z13AfterLoadGamev()
{
	if (std::getenv("OPENTTD_ORDERS_CLIENT") == nullptr) return __real__Z13AfterLoadGamev();
	OrdersClient client;
	bool okay = __real__Z13AfterLoadGamev();
	client.Finish();
	return okay;
}
#endif
