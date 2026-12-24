/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_group.cpp Implementation of ScriptGroup. */

#include "../../stdafx.h"
#include "script_group.hpp"
#include "../script_instance.hpp"
#include "../../string_func.h"
#include "../../strings_func.h"
#include "../../autoreplace_cmd.h"
#include "../../group_cmd.h"
#include "../../settings_cmd.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ GroupID ScriptGroup::CreateGroup(ScriptVehicle::VehicleType vehicle_type, GroupID parent_group_id)
{
	if (!ScriptObject::DoPlanned<CMD_CREATE_GROUP>(&ScriptInstance::DoCommandReturnGroupID, &openttd_rust_script_group_create, static_cast<uint32_t>(vehicle_type), parent_group_id.base())) return GROUP_INVALID;

	/* In case of test-mode, we return GroupID 0 */
	return GroupID::Begin();
}

/* static */ bool ScriptGroup::DeleteGroup(GroupID group_id)
{
	return ScriptObject::DoPlanned<CMD_DELETE_GROUP>(nullptr, &openttd_rust_script_group_delete, group_id.base());
}

/* static */ bool ScriptGroup::SetName(GroupID group_id, Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_ALTER_GROUP>(nullptr, &openttd_rust_script_group_set_name, group_id.base(), &counter.input);
}

/* static */ std::optional<std::string> ScriptGroup::GetName(GroupID group_id)
{
	if (!IsValidGroup(group_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_GROUP_NAME, group_id), {});
}

/* static */ bool ScriptGroup::SetParent(GroupID group_id, GroupID parent_group_id)
{
	return ScriptObject::DoPlanned<CMD_ALTER_GROUP>(nullptr, &openttd_rust_script_group_set_parent, group_id.base(), parent_group_id.base());
}

/* static */ bool ScriptGroup::EnableAutoReplaceProtection(GroupID group_id, bool enable)
{
	return ScriptObject::DoPlanned<CMD_SET_GROUP_FLAG>(nullptr, &openttd_rust_script_group_enable_auto_replace_protection, group_id.base(), enable);
}

/* static */ bool ScriptGroup::MoveVehicle(GroupID group_id, VehicleID vehicle_id)
{
	return ScriptObject::DoPlanned<CMD_ADD_VEHICLE_GROUP>(nullptr, &openttd_rust_script_group_move_vehicle, group_id.base(), vehicle_id.base());
}

/* static */ bool ScriptGroup::EnableWagonRemoval(bool enable_removal)
{
	OpenTTDScriptCommandPlan plan{};
	uint8_t command = openttd_rust_script_group_enable_wagon_removal(&plan, &GetRustScriptHostServices(), enable_removal);
	if (command != 1) return command != 0;

	return ScriptObject::DoPlanned<CMD_CHANGE_COMPANY_SETTING>(nullptr, plan);
}

/* static */ bool ScriptGroup::SetAutoReplace(GroupID group_id, EngineID engine_id_old, EngineID engine_id_new)
{
	return ScriptObject::DoPlanned<CMD_SET_AUTOREPLACE>(nullptr, &openttd_rust_script_group_set_auto_replace, group_id.base(), engine_id_old.base(), engine_id_new.base());
}

/* static */ bool ScriptGroup::StopAutoReplace(GroupID group_id, EngineID engine_id)
{
	return ScriptObject::DoPlanned<CMD_SET_AUTOREPLACE>(nullptr, &openttd_rust_script_group_stop_auto_replace, group_id.base(), engine_id.base());
}

/* static */ bool ScriptGroup::SetPrimaryColour(GroupID group_id, ScriptCompany::Colours colour)
{
	return ScriptObject::DoPlanned<CMD_SET_GROUP_LIVERY>(nullptr, &openttd_rust_script_group_set_primary_colour, group_id.base(), static_cast<uint32_t>(colour));
}

/* static */ bool ScriptGroup::SetSecondaryColour(GroupID group_id, ScriptCompany::Colours colour)
{
	return ScriptObject::DoPlanned<CMD_SET_GROUP_LIVERY>(nullptr, &openttd_rust_script_group_set_secondary_colour, group_id.base(), static_cast<uint32_t>(colour));
}
