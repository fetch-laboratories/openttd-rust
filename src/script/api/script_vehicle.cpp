/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_vehicle.cpp Implementation of ScriptVehicle. */

#include "../../stdafx.h"
#include "script_vehicle.hpp"
#include "script_text.hpp"
#include "../script_instance.hpp"
#include "../../string_func.h"
#include "../../strings_func.h"
#include "../../roadveh_cmd.h"
#include "../../train_cmd.h"
#include "../../vehicle_cmd.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ VehicleID ScriptVehicle::BuildVehicle(TileIndex depot, EngineID engine_id)
{
	if (!ScriptObject::DoPlanned<CMD_BUILD_VEHICLE>(&ScriptInstance::DoCommandReturnVehicleID, &openttd_rust_script_vehicle_build, depot.base(), engine_id.base())) return VEHICLE_INVALID;

	/* In case of test-mode, we return VehicleID 0 */
	return VehicleID::Begin();
}

/* static */ VehicleID ScriptVehicle::BuildVehicleWithRefit(TileIndex depot, EngineID engine_id, CargoType cargo)
{
	if (!ScriptObject::DoPlanned<CMD_BUILD_VEHICLE>(&ScriptInstance::DoCommandReturnVehicleID, &openttd_rust_script_vehicle_build_with_refit, depot.base(), engine_id.base(), cargo)) return VEHICLE_INVALID;

	/* In case of test-mode, we return VehicleID 0 */
	return VehicleID::Begin();
}

/* static */ VehicleID ScriptVehicle::CloneVehicle(TileIndex depot, VehicleID vehicle_id, bool share_orders)
{
	if (!ScriptObject::DoPlanned<CMD_CLONE_VEHICLE>(&ScriptInstance::DoCommandReturnVehicleID, &openttd_rust_script_vehicle_clone, depot.base(), vehicle_id.base(), share_orders)) return VEHICLE_INVALID;

	/* In case of test-mode, we return VehicleID 0 */
	return VehicleID::Begin();
}

/* static */ bool ScriptVehicle::MoveWagon(VehicleID source_vehicle_id, SQInteger source_wagon, SQInteger dest_vehicle_id, SQInteger dest_wagon)
{
	return ScriptObject::DoPlanned<CMD_MOVE_RAIL_VEHICLE>(nullptr, &openttd_rust_script_vehicle_move_wagon, source_vehicle_id.base(), source_wagon, dest_vehicle_id, dest_wagon);
}

/* static */ bool ScriptVehicle::MoveWagonChain(VehicleID source_vehicle_id, SQInteger source_wagon, SQInteger dest_vehicle_id, SQInteger dest_wagon)
{
	return ScriptObject::DoPlanned<CMD_MOVE_RAIL_VEHICLE>(nullptr, &openttd_rust_script_vehicle_move_wagon_chain, source_vehicle_id.base(), source_wagon, dest_vehicle_id, dest_wagon);
}

/* static */ bool ScriptVehicle::RefitVehicle(VehicleID vehicle_id, CargoType cargo)
{
	return ScriptObject::DoPlanned<CMD_REFIT_VEHICLE>(nullptr, &openttd_rust_script_vehicle_refit, vehicle_id.base(), cargo);
}

/* static */ bool ScriptVehicle::SellVehicle(VehicleID vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_SELL_VEHICLE>(nullptr, &openttd_rust_script_vehicle_sell, vehicle_id.base());
}

/* static */ bool ScriptVehicle::SellWagon(VehicleID vehicle_id, SQInteger wagon)
{
	return ScriptObject::DoPlanned<CMD_SELL_VEHICLE>(nullptr, &openttd_rust_script_vehicle_sell_wagon, vehicle_id.base(), wagon);
}

/* static */ bool ScriptVehicle::SellWagonChain(VehicleID vehicle_id, SQInteger wagon)
{
	return ScriptObject::DoPlanned<CMD_SELL_VEHICLE>(nullptr, &openttd_rust_script_vehicle_sell_wagon_chain, vehicle_id.base(), wagon);
}

/* static */ bool ScriptVehicle::SendVehicleToDepot(VehicleID vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_SEND_VEHICLE_TO_DEPOT>(nullptr, &openttd_rust_script_vehicle_send_to_depot, vehicle_id.base());
}

/* static */ bool ScriptVehicle::SendVehicleToDepotForServicing(VehicleID vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_SEND_VEHICLE_TO_DEPOT>(nullptr, &openttd_rust_script_vehicle_send_to_depot_for_servicing, vehicle_id.base());
}

/* static */ bool ScriptVehicle::StartStopVehicle(VehicleID vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_START_STOP_VEHICLE>(nullptr, &openttd_rust_script_vehicle_start_stop, vehicle_id.base());
}

/* static */ bool ScriptVehicle::ReverseVehicle(VehicleID vehicle_id)
{
	OpenTTDScriptCommandPlan plan{};
	uint8_t command = openttd_rust_script_vehicle_reverse(&plan, &GetRustScriptHostServices(), vehicle_id.base());
	if (command == 0) return false;
	if (command == 1) return ScriptObject::DoPlanned<CMD_TURN_ROADVEH>(nullptr, plan);

	return ScriptObject::DoPlanned<CMD_REVERSE_TRAIN_DIRECTION>(nullptr, plan);
}

/* static */ bool ScriptVehicle::SetName(VehicleID vehicle_id, Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_RENAME_VEHICLE>(nullptr, &openttd_rust_script_vehicle_set_name, vehicle_id.base(), &counter.input);
}

/* static */ std::optional<std::string> ScriptVehicle::GetName(VehicleID vehicle_id)
{
	if (!IsPrimaryVehicle(vehicle_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_VEHICLE_NAME, vehicle_id), {});
}
