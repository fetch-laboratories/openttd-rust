/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_engine.cpp Implementation of ScriptEngine. */

#include "../../stdafx.h"
#include "script_engine.hpp"
#include "../../strings_func.h"
#include "../../engine_cmd.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ std::optional<std::string> ScriptEngine::GetName(EngineID engine_id)
{
	if (!IsValidEngine(engine_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_ENGINE_NAME, engine_id), {});
}

/* static */ ScriptList *ScriptEngine::GetAllRailTypes(EngineID engine_id)
{
	if (GetVehicleType(engine_id) != ScriptVehicle::VT_RAIL) return nullptr;

	ScriptList *list = new ScriptList();
	openttd_rust_script_engine_all_rail_types(&GetRustScriptHostServices(), engine_id.base(), list->GetRustListOwner());
	return list;
}

/* static */ bool ScriptEngine::EnableForCompany(EngineID engine_id, ScriptCompany::CompanyID company)
{
	return ScriptObject::DoPlanned<CMD_ENGINE_CTRL>(nullptr, &openttd_rust_script_engine_enable_for_company, engine_id.base(), static_cast<int32_t>(company));
}

/* static */ bool ScriptEngine::DisableForCompany(EngineID engine_id, ScriptCompany::CompanyID company)
{
	return ScriptObject::DoPlanned<CMD_ENGINE_CTRL>(nullptr, &openttd_rust_script_engine_disable_for_company, engine_id.base(), static_cast<int32_t>(company));
}
