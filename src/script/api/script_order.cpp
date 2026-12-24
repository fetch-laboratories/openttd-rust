/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_order.cpp Implementation of ScriptOrder. */

#include "../../stdafx.h"
#include "script_order.hpp"
#include "../script_instance.hpp"
#include "../../order_cmd.h"

#include "../../safeguards.h"

/* static */ bool ScriptOrder::SetOrderJumpTo(VehicleID vehicle_id, OrderPosition order_position, OrderPosition jump_to)
{
	return ScriptObject::DoPlanned<CMD_MODIFY_ORDER>(nullptr, &openttd_rust_script_order_set_order_jump_to, vehicle_id.base(), order_position, jump_to);
}

/* static */ bool ScriptOrder::SetOrderCondition(VehicleID vehicle_id, OrderPosition order_position, OrderCondition condition)
{
	return ScriptObject::DoPlanned<CMD_MODIFY_ORDER>(nullptr, &openttd_rust_script_order_set_order_condition, vehicle_id.base(), order_position, condition);
}

/* static */ bool ScriptOrder::SetOrderCompareFunction(VehicleID vehicle_id, OrderPosition order_position, CompareFunction compare)
{
	return ScriptObject::DoPlanned<CMD_MODIFY_ORDER>(nullptr, &openttd_rust_script_order_set_order_compare_function, vehicle_id.base(), order_position, compare);
}

/* static */ bool ScriptOrder::SetOrderCompareValue(VehicleID vehicle_id, OrderPosition order_position, SQInteger value)
{
	return ScriptObject::DoPlanned<CMD_MODIFY_ORDER>(nullptr, &openttd_rust_script_order_set_order_compare_value, vehicle_id.base(), order_position, value);
}

/* static */ bool ScriptOrder::SetStopLocation(VehicleID vehicle_id, OrderPosition order_position, StopLocation stop_location)
{
	return ScriptObject::DoPlanned<CMD_MODIFY_ORDER>(nullptr, &openttd_rust_script_order_set_stop_location, vehicle_id.base(), order_position, stop_location);
}

/* static */ bool ScriptOrder::SetOrderRefit(VehicleID vehicle_id, OrderPosition order_position, CargoType refit_cargo)
{
	return ScriptObject::DoPlanned<CMD_ORDER_REFIT>(nullptr, &openttd_rust_script_order_set_order_refit, vehicle_id.base(), order_position, refit_cargo);
}

/* static */ bool ScriptOrder::AppendOrder(VehicleID vehicle_id, TileIndex destination, ScriptOrderFlags order_flags)
{
	return ScriptObject::DoPlanned<CMD_INSERT_ORDER>(nullptr, &openttd_rust_script_order_append_order, vehicle_id.base(), destination.base(), order_flags);
}

/* static */ bool ScriptOrder::AppendConditionalOrder(VehicleID vehicle_id, OrderPosition jump_to)
{
	return ScriptObject::DoPlanned<CMD_INSERT_ORDER>(nullptr, &openttd_rust_script_order_append_conditional_order, vehicle_id.base(), jump_to);
}

/* static */ bool ScriptOrder::InsertOrder(VehicleID vehicle_id, OrderPosition order_position, TileIndex destination, ScriptOrder::ScriptOrderFlags order_flags)
{
	return ScriptObject::DoPlanned<CMD_INSERT_ORDER>(nullptr, &openttd_rust_script_order_insert_order, vehicle_id.base(), order_position, destination.base(), order_flags);
}

/* static */ bool ScriptOrder::InsertConditionalOrder(VehicleID vehicle_id, OrderPosition order_position, OrderPosition jump_to)
{
	return ScriptObject::DoPlanned<CMD_INSERT_ORDER>(nullptr, &openttd_rust_script_order_insert_conditional_order, vehicle_id.base(), order_position, jump_to);
}

/* static */ bool ScriptOrder::RemoveOrder(VehicleID vehicle_id, OrderPosition order_position)
{
	return ScriptObject::DoPlanned<CMD_DELETE_ORDER>(nullptr, &openttd_rust_script_order_remove_order, vehicle_id.base(), order_position);
}

/* static */ bool ScriptOrder::SkipToOrder(VehicleID vehicle_id, OrderPosition next_order)
{
	return ScriptObject::DoPlanned<CMD_SKIP_TO_ORDER>(nullptr, &openttd_rust_script_order_skip_to_order, vehicle_id.base(), next_order);
}

/**
 * Callback handler as SetOrderFlags possibly needs multiple DoCommand calls
 * to be able to set all order flags correctly. As we need to wait till the
 * command has completed before we know the next bits to change we need to
 * call the function multiple times. Each time it'll reduce the difference
 * between the wanted and the current order.
 * @param instance The script instance we are doing the callback for.
 */
static void _DoCommandReturnSetOrderFlags(class ScriptInstance &instance)
{
	ScriptObject::SetLastCommandRes(ScriptOrder::_SetOrderFlags());
	ScriptInstance::DoCommandReturn(instance);
}

/* static */ bool ScriptOrder::_SetOrderFlags()
{
	OpenTTDScriptCommandPlan plan{};
	uint8_t round = openttd_rust_script_order_set_order_flags_round(&plan, &GetRustScriptHostServices());
	if (round != 1) return round != 0;
	return ScriptObject::DoPlanned<CMD_MODIFY_ORDER>(&::_DoCommandReturnSetOrderFlags, plan);
}

/* static */ bool ScriptOrder::SetOrderFlags(VehicleID vehicle_id, OrderPosition order_position, ScriptOrder::ScriptOrderFlags order_flags)
{
	openttd_rust_script_order_set_order_flags(vehicle_id.base(), order_position, order_flags);
	return ScriptOrder::_SetOrderFlags();
}

/* static */ bool ScriptOrder::MoveOrder(VehicleID vehicle_id, OrderPosition order_position_move, OrderPosition order_position_target)
{
	return ScriptObject::DoPlanned<CMD_MOVE_ORDER>(nullptr, &openttd_rust_script_order_move_order, vehicle_id.base(), order_position_move, order_position_target);
}

/* static */ bool ScriptOrder::CopyOrders(VehicleID vehicle_id, VehicleID main_vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_CLONE_ORDER>(nullptr, &openttd_rust_script_order_copy_orders, vehicle_id.base(), main_vehicle_id.base());
}

/* static */ bool ScriptOrder::ShareOrders(VehicleID vehicle_id, VehicleID main_vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_CLONE_ORDER>(nullptr, &openttd_rust_script_order_share_orders, vehicle_id.base(), main_vehicle_id.base());
}

/* static */ bool ScriptOrder::UnshareOrders(VehicleID vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_CLONE_ORDER>(nullptr, &openttd_rust_script_order_unshare_orders, vehicle_id.base());
}
