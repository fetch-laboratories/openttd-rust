/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_scheduler_table.h The vehicle scheduler tables C++ fills for Rust; only the C++ that fills or calls them includes this header. */
#ifndef RUST_VEHICLE_SCHEDULER_TABLE_H
#define RUST_VEHICLE_SCHEDULER_TABLE_H
#include "vehicle_ffi.h"

struct Vehicle;
struct OpenTTDCargoStorageServices;
struct OpenTTDSharedServices;
struct OpenTTDStationServices;
struct OpenTTDStationLoading;
struct OpenTTDFleetTransactionServices;
struct OpenTTDFleetGroupServices;
struct OpenTTDAircraftLeaves;
struct OpenTTDDisasterServices;
struct OpenTTDRoadCommandSlot;
struct OpenTTDRoadLeaves;
struct OpenTTDShipLeaves;
struct OpenTTDTrainServices;
#include "abi-table-scheduler.h"
struct OpenTTDCommandCost;
struct OpenTTDVehicleVisits;
struct OpenTTDVehicleSchedulerTables {
	const OpenTTDCargoStorageServices *cargo;
	const OpenTTDFleetGroupServices *group;
	const OpenTTDStationLoading *loading;
	OpenTTDCommandCost *refit_cost;
	OpenTTDCommandCost *refit_temporary;
	OpenTTDRoadCommandSlot *road_slot; ///< The session frame's road command slot for the vehicle tick; null on calendar day.
	const OpenTTDVehicleSchedulerServices *scheduler;
	const OpenTTDStationServices *station;
	const OpenTTDFleetTransactionServices *transaction;
	const OpenTTDVehicleVisits *visits;
};
#endif /* RUST_VEHICLE_SCHEDULER_TABLE_H */
