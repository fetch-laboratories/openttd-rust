/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle.cpp Base implementations of all vehicles. */

#include "stdafx.h"
#include "error.h"
#include "roadveh.h"
#include "ship.h"
#include "timetable.h"
#include "viewport_func.h"
#include "news_func.h"
#include "command_func.h"
#include "company_func.h"
#include "train.h"
#include "aircraft.h"
#include "newgrf_debug.h"
#include "newgrf_station.h"
#include "group_gui.h"
#include "strings_func.h"
#include "vehicle_func.h"
#include "autoreplace_func.h"
#include "autoreplace_gui.h"
#include "station_base.h"
#include "ai/ai.hpp"
#include "depot_func.h"
#include "network/network.h"
#include "core/pool_func.hpp"
#include "economy_base.h"
#include "articulated_vehicles.h"
#include "roadstop_base.h"
#include "core/random_func.hpp"
#include "core/backup_type.hpp"
#include "core/container_func.hpp"
#include "order_backup.h"
#include "sound_func.h"
#include "effectvehicle_func.h"
#include "effectvehicle_base.h"
#include "vehiclelist.h"
#include "bridge_map.h"
#include "tunnel_map.h"
#include "depot_map.h"
#include "linkgraph/linkgraph.h"
#include "framerate_type.h"
#include "autoreplace_cmd.h"
#include "misc_cmd.h"
#include "train_cmd.h"
#include "vehicle_cmd.h"
#include "newgrf_roadstop.h"
#include "timer/timer.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "timer/timer_game_tick.h"

#include "table/strings.h"

#include "rust/presentation_services.h"
#include "rust/vehicle_services.h"
#include "rust/company_identity_ffi.h"
#include "rust/command_cost_services.h"
#include "rust/vehicle_visits_ffi.h"
#include "rust/clock_ffi.h"
#include "rust/services_station.h"
#include "rust/services_linkgraph.h"
#include "rust/vehicle_transaction_ffi.h"

#include "rust/movement_ffi.h"

#include "safeguards.h"

const OpenTTDVehicleVisits &GetRustVehicleVisits() noexcept
{
	static const OpenTTDVehicleVisits services{
		.links = &GetRustStationLinks(),
		.loading = &GetRustStationLoading(),
		.refit = &GetRustVehicleRefitServices(),
		.schedule = &LinkGraphSchedule::services,
		.shared = &GetRustSharedServices(),
		.station = &GetRustStationServices(),
	};
	return services;
}

/** The pool with all our precious vehicles. */
VehiclePool _vehicle_pool("Vehicle");

/**
 * Displays a "NewGrf Bug" error message for a engine, and pauses the game if not networking.
 * @param engine The engine that caused the problem
 * @param part1  Part 1 of the error message, taking the grfname as parameter 1
 * @param part2  Part 2 of the error message, taking the engine as parameter 2
 * @param bug_type Flag to check and set in grfconfig
 * @param critical Shall the "OpenTTD might crash"-message be shown when the player tries to unpause?
 */
void ShowNewGrfVehicleError(EngineID engine, StringID part1, StringID part2, GRFBug bug_type, bool critical)
{
	const Engine *e = Engine::Get(engine);
	GRFConfig *grfconfig = GetGRFConfig(e->GetGRFID());

	/* Missing GRF. Nothing useful can be done in this situation. */
	if (grfconfig == nullptr) return;

	if (!grfconfig->grf_bugs.Test(bug_type)) {
		grfconfig->grf_bugs.Set(bug_type);
		ShowErrorMessage(GetEncodedString(part1, GetName(*grfconfig)),
			GetEncodedString(part2, std::monostate{}, engine), WL_CRITICAL);
		if (!_networking) Command<CMD_PAUSE>::Do(DoCommandFlag::Execute, critical ? PauseMode::Error : PauseMode::Normal, true);
	}

	/* debug output */
	Debug(grf, 0, "{}", StrMakeValid(GetString(part1, GetName(*grfconfig))));

	Debug(grf, 0, "{}", StrMakeValid(GetString(part2, std::monostate{}, engine)));
}

/** Bind at record-owner initialization, before subsequent base/member construction. */
BaseVehicle::BaseVehicle(VehicleType type, Vehicle *shell, VehicleID index)
	: record(openttd_rust_vehicle_record_new(nullptr, type)),
	  pool_record(_vehicle_pool, index.base(), shell, this->record, RUST_POOL_UNBOUND)
{
	this->record->index = index.base();
}

BaseVehicle::~BaseVehicle() = default;

/** Vehicle constructor; common shell and owner links start at their original point. */
Vehicle::Vehicle(VehicleType type) : BaseVehicle(type, this, this->index)
{
	this->pool_record.PublishShell(this);
	/* Start the order's lifetime in the record's storage, with the defaults it already holds. */
	new (this->record->orders->current_order.bytes) Order{};
}

VehiclesOnTile::Iterator::Iterator(TileIndex tile) : cursor(openttd_rust_occupancy_on_tile(&GetRustSharedServices(), tile.base())) {}
void VehiclesOnTile::Iterator::Increment() { openttd_rust_occupancy_on_advance(&this->cursor); }

/**
 * Ensure there is no vehicle at the ground at the given position.
 * @param tile Position to examine.
 * @return Succeeded command (ground is free) or failed command (a vehicle is found).
 */
CommandCost EnsureNoVehicleOnGround(TileIndex tile)
{
	CommandCost out;
	openttd_rust_occupancy_ground(&GetRustCommandServices(), RustCommandCost(&out), tile.base());
	return out;
}

void ResetVehicleHash()
{
	openttd_rust_occupancy_reset(&GetRustVehicleSchedulerServices());
}

int Vehicle::GetDisplaySpeed() const
{
	return openttd_rust_vehicle_display_speed(RustVehicle(this));
}

Money Vehicle::GetRunningCost() const
{
	return openttd_rust_vehicle_running_cost(&GetRustVehicleSchedulerServices(), RustVehicle(this));
}

/**
 * List of vehicles that should check for autoreplace this tick.
 * Mapping of vehicle -> leave depot immediately after autoreplace.
 */
#include "rust/fleet_ffi.h"

/**
 * Retrieves the engine of the vehicle.
 * @return Engine of the vehicle.
 * @pre HasEngineType() == true
 */
const Engine *Vehicle::GetEngine() const
{
	return Engine::Get(this->GetEngineType());
}

void Vehicle::GetImage(Direction direction, EngineImageType image_type, VehicleSpriteSeq *result) const
{
	openttd_rust_vehicle_get_image(&GetRustVehicleResolverServices(), RustVehicle(this), direction, image_type, result);
}

/**
 * Retrieve the NewGRF the vehicle is tied to.
 * This is the GRF providing the Action 3 for the engine type.
 * @return NewGRF associated to the vehicle.
 */
const GRFFile *Vehicle::GetGRF() const
{
	return this->GetEngine()->GetGRF();
}

/**
 * Retrieve the GRF ID of the NewGRF the vehicle is tied to.
 * This is the GRF providing the Action 3 for the engine type.
 * @return GRF ID of the associated NewGRF.
 */
uint32_t Vehicle::GetGRFID() const
{
	return this->GetEngine()->GetGRFID();
}

/**
 * Shift all dates by given interval.
 * This is useful if the date has been modified with the cheat menu.
 * @param interval Number of days to be added or subtracted.
 */
void Vehicle::ShiftDates(TimerGameEconomy::Date interval)
{
	openttd_rust_vehicle_shift_dates(this->record, interval.base());
}

/** Rust runs the original's destructor bodies before it frees the shell; a cleaned pool deletes the shells without them. */
Vehicle::~Vehicle()
{
	if (CleaningPool()) this->GetCargo().OnCleanPool();
}

/** The end of a deletion: free the shell, and with it the record. */
void RustVehicleDestroy(OpenTTDVehicle *v) noexcept
{
	delete Vehicle::FromRecord(v);
}

#include "rust/vehicle_ffi.h"
#include "rust/vehicle_scheduler_table.h"
#include "rust/station_service_ffi.h"
#include "rust/vehicle_refit_ffi.h"
OpenTTDVehicleSchedulerTables RustVehicleSchedulerTables(OpenTTDCommandCost *refit_cost, OpenTTDCommandCost *temporary, OpenTTDRoadCommandSlot *road_slot) noexcept
{
	return {
		.group = &FleetGroupServices(),
		.loading = &GetRustStationLoading(),
		.refit_cost = refit_cost,
		.refit_temporary = temporary,
		.road_slot = road_slot,
		.scheduler = &GetRustVehicleSchedulerServices(),
		.station = &GetRustStationServices(),
		.transaction = &FleetTransactionServices(),
		.visits = &GetRustVehicleVisits(),
	};
}

/**
 * Vehicle entirely entered the depot, update its status, orders, vehicle windows, service it, etc.
 * @param v Vehicle that entered a depot.
 */
void VehicleEnterDepot(Vehicle *v)
{
	openttd_rust_visit_enter_depot(RustVehicle(v), &GetRustVehicleVisits());
}

/**
 * Update the position of the vehicle. This will update the hash that tells
 *  which vehicles are on a tile.
 */
void Vehicle::UpdatePosition()
{
	openttd_rust_occupancy_update(&GetRustSharedServices(), RustVehicle(this), false);
}

/**
 * Call the tile callback function for a vehicle entering a tile
 * @param v    Vehicle entering the tile
 * @param tile Tile entered
 * @param x    X position
 * @param y    Y position
 * @return Some meta-data over the to be entered tile.
 * @see VehicleEnterTileStates to see what the bits in the return value mean.
 */
VehicleEnterTileStates VehicleEnterTile(Vehicle *v, TileIndex tile, int x, int y)
{
	return VehicleEnterTileStates{openttd_rust_movement_enter(&GetRustMovementServices(), RustVehicle(v), tile.base(), x, y)};
}

/**
 * Check whether we can build infrastructure for the given
 * vehicle type. This to disable building stations etc. when
 * you are not allowed/able to have the vehicle type yet.
 * @param type the vehicle type to check this for
 * @return true if there is any reason why you may build
 *         the infrastructure for the given vehicle type
 */
bool CanBuildVehicleInfrastructure(VehicleType type, uint8_t subtype)
{
	return openttd_rust_can_build_vehicle_infrastructure(type, subtype, &GetRustSharedServices()) != 0;
}

/**
 * Determines the #LiveryScheme for a vehicle.
 * @param engine_type Engine of the vehicle.
 * @param parent_engine_type Engine of the front vehicle, #EngineID::Invalid() if vehicle is at front itself.
 * @param v the vehicle, \c nullptr if in purchase list etc.
 * @return livery scheme to use.
 */
LiveryScheme GetEngineLiveryScheme(EngineID engine_type, EngineID parent_engine_type, const Vehicle *v)
{
	return openttd_rust_engine_livery_scheme(&GetRustCompanyIdentityServices(), engine_type.base(), parent_engine_type.base(), RustVehicle(const_cast<Vehicle *>(v)));
}

/**
 * Get the colour map for a vehicle.
 * @param v Vehicle to get colour map for
 * @return A ready-to-use palette modifier
 */
PaletteID GetVehiclePalette(const Vehicle *v)
{
	return openttd_rust_get_vehicle_palette(RustVehicle(v));
}

void Vehicle::DeleteUnreachedImplicitOrders()
{
	openttd_rust_delete_implicit(this->record, &GetRustOrdersLeaves());
}

/**
 * Prepare everything to begin the loading when arriving at a station.
 * @pre IsTileType(this->tile, MP_STATION) || this->type == VEH_SHIP.
 */

/**
 * Handle the loading of the vehicle; when not it skips through dummy
 * orders and does nothing in all other cases.
 * @param mode is the non-first call for this vehicle in this tick?
 */

/**
 * Check if the previous order is a depot unbunching order.
 * @return true Iff the previous order is a depot order with the unbunch flag.
 */

/**
 * Check whether a vehicle inside a depot is waiting for unbunching.
 * @return True if the vehicle must continue waiting, or false if it may try to leave the depot.
 */
bool Vehicle::IsWaitingForUnbunching() const
{
	assert(this->IsInDepot()); return openttd_rust_wait_unbunching(this->record) != 0;
};

/**
 * Can this station be used by the given engine type?
 * @param engine_type the type of vehicles to test
 * @param st the station to test for
 * @return true if and only if the vehicle of the type can use this station.
 * @note For road vehicles the Vehicle is needed to determine whether it can
 *       use the station. This function will return true for road vehicles
 *       when at least one of the facilities is available.
 */
bool CanVehicleUseStation(EngineID engine_type, const Station *st)
{
	return openttd_rust_can_engine_use_station(engine_type.base(), st->record, &GetAirportResolverServices());
}

/**
 * Can this station be used by the given vehicle?
 * @param v the vehicle to test
 * @param st the station to test for
 * @return true if and only if the vehicle can use this station.
 */
bool CanVehicleUseStation(const Vehicle *v, const Station *st)
{
	return openttd_rust_can_vehicle_use_station(RustVehicle(v), st->record, &GetAirportResolverServices());
}

/**
 * Access the ground vehicle cache of the vehicle.
 * @pre The vehicle is a #GroundVehicle.
 * @return #GroundVehicleCache of the vehicle.
 */
GroundVehicleCache *Vehicle::GetGroundVehicleCache()
{
	assert(this->IsGroundVehicle());
	if (this->GetType() == VEH_TRAIN) {
		return &Train::From(this)->Record().ground->cache;
	} else {
		return &RoadVehicle::From(this)->Record().ground->cache;
	}
}

/**
 * Access the ground vehicle cache of the vehicle.
 * @pre The vehicle is a #GroundVehicle.
 * @return #GroundVehicleCache of the vehicle.
 */
const GroundVehicleCache *Vehicle::GetGroundVehicleCache() const
{
	assert(this->IsGroundVehicle());
	if (this->GetType() == VEH_TRAIN) {
		return &Train::From(this)->Record().ground->cache;
	} else {
		return &RoadVehicle::From(this)->Record().ground->cache;
	}
}

/**
 * Access the ground vehicle flags of the vehicle.
 * @pre The vehicle is a #GroundVehicle.
 * @return #GroundVehicleFlags of the vehicle.
 */
uint16_t &Vehicle::GetGroundVehicleFlags()
{
	assert(this->IsGroundVehicle());
	if (this->GetType() == VEH_TRAIN) {
		return Train::From(this)->Record().ground->flags;
	} else {
		return RoadVehicle::From(this)->Record().ground->flags;
	}
}

/**
 * Access the ground vehicle flags of the vehicle.
 * @pre The vehicle is a #GroundVehicle.
 * @return #GroundVehicleFlags of the vehicle.
 */
const uint16_t &Vehicle::GetGroundVehicleFlags() const
{
	assert(this->IsGroundVehicle());
	if (this->GetType() == VEH_TRAIN) {
		return Train::From(this)->Record().ground->flags;
	} else {
		return RoadVehicle::From(this)->Record().ground->flags;
	}
}

/**
 * Calculates the set of vehicles that will be affected by a given selection.
 * @param[in,out] set Set of affected vehicles.
 * @param v First vehicle of the selection.
 * @param num_vehicles Number of vehicles in the selection (not counting articulated parts).
 * @pre \a set must be empty.
 * @post \a set will contain the vehicles that will be refitted.
 */
void GetVehicleSet(VehicleSet &set, Vehicle *v, uint8_t num_vehicles)
{
	openttd_rust_vehicle_selection_set(RustVehicle(v), num_vehicles, &set, [](void *set, uint32_t id) { include(*static_cast<VehicleSet *>(set), VehicleID(id)); });
}

/**
 * Calculates the maximum weight of the ground vehicle when loaded.
 * @return Weight in tonnes
 */
uint32_t Vehicle::GetDisplayMaxWeight() const
{
	uint32_t max_weight = 0;

	for (const Vehicle *u = this; u != nullptr; u = u->Next()) {
		max_weight += u->GetMaxWeight();
	}

	return max_weight;
}

/**
 * Calculates the minimum power-to-weight ratio using the maximum weight of the ground vehicle
 * @return power-to-weight ratio in 10ths of hp(I) per tonne
 */
uint32_t Vehicle::GetDisplayMinPowerToWeight() const
{
	uint32_t max_weight = GetDisplayMaxWeight();
	if (max_weight == 0) return 0;
	return GetGroundVehicleCache()->cached_power * 10u / max_weight;
}

/**
 * Checks if two vehicle chains have the same list of engines.
 * @param v1 First vehicle chain.
 * @param v1 Second vehicle chain.
 * @return True if same, false if different.
 */
bool VehiclesHaveSameEngineList(const Vehicle *v1, const Vehicle *v2)
{
	while (true) {
		if (v1 == nullptr && v2 == nullptr) return true;
		if (v1 == nullptr || v2 == nullptr) return false;
		if (v1->GetEngine() != v2->GetEngine()) return false;
		v1 = v1->GetNextVehicle();
		v2 = v2->GetNextVehicle();
	}
}

/**
 * Checks if two vehicles have the same list of orders.
 * @param v1 First vehicles.
 * @param v1 Second vehicles.
 * @return True if same, false if different.
 */
bool VehiclesHaveSameOrderList(const Vehicle *v1, const Vehicle *v2)
{
	return std::ranges::equal(v1->Orders(), v2->Orders(), [](const Order &o1, const Order &o2) { return o1.Equals(o2); });
}

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDVehicleVisits.hpp"
bool CheckAbi_vehicle()
{
	return AbiServicesComplete(GetRustVehicleVisits());
}
