/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_town.cpp Implementation of ScriptTown. */

#include "../../stdafx.h"
#include "script_town.hpp"
#include "script_text.hpp"
#include "../../string_func.h"
#include "../../strings_func.h"
#include "../../town_cmd.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ std::optional<std::string> ScriptTown::GetName(TownID town_id)
{
	if (!IsValidTown(town_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_TOWN_NAME, town_id), {});
}

/* static */ bool ScriptTown::SetName(TownID town_id, Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_RENAME_TOWN>(nullptr, &openttd_rust_script_town_set_name, town_id.base(), &counter.input);
}

/* static */ bool ScriptTown::SetText(TownID town_id, Text *text)
{
	ScriptTextHolder counter(text);
	return ScriptObject::DoPlanned<CMD_TOWN_SET_TEXT>(nullptr, &openttd_rust_script_town_set_text, town_id.base(), &counter.input);
}

/* static */ bool ScriptTown::SetCargoGoal(TownID town_id, ScriptCargo::TownEffect towneffect_id, SQInteger goal)
{
	return ScriptObject::DoPlanned<CMD_TOWN_CARGO_GOAL>(nullptr, &openttd_rust_script_town_set_cargo_goal, town_id.base(), static_cast<int32_t>(towneffect_id), goal);
}

/* static */ bool ScriptTown::SetGrowthRate(TownID town_id, SQInteger days_between_town_growth)
{
	return ScriptObject::DoPlanned<CMD_TOWN_GROWTH_RATE>(nullptr, &openttd_rust_script_town_set_growth_rate, town_id.base(), days_between_town_growth);
}

/* static */ bool ScriptTown::PerformTownAction(TownID town_id, TownAction town_action)
{
	return ScriptObject::DoPlanned<CMD_DO_TOWN_ACTION>(nullptr, &openttd_rust_script_town_perform_town_action, &GetRustTownCommandServices(), town_id.base(), static_cast<int32_t>(town_action));
}

/* static */ bool ScriptTown::ExpandTown(TownID town_id, SQInteger houses)
{
	return ScriptObject::DoPlanned<CMD_EXPAND_TOWN>(nullptr, &openttd_rust_script_town_expand_town, town_id.base(), houses);
}

/* static */ bool ScriptTown::FoundTown(TileIndex tile, TownSize size, bool city, RoadLayout layout, Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_FOUND_TOWN>(nullptr, &openttd_rust_script_town_found_town, tile.base(), static_cast<int32_t>(size), city, static_cast<int32_t>(layout), &counter.input);
}

/* static */ bool ScriptTown::ChangeRating(TownID town_id, ScriptCompany::CompanyID company, SQInteger delta)
{
	return ScriptObject::DoPlanned<CMD_TOWN_RATING>(nullptr, &openttd_rust_script_town_change_rating, town_id.base(), static_cast<int32_t>(company), delta);
}
