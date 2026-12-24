/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_event_types.cpp Implementation of all EventTypes. */

#include "../../stdafx.h"
#include "script_event_types.hpp"
#include "../../strings_func.h"
#include "../../string_func.h"
#include "../../economy_cmd.h"
#include "../../engine_cmd.h"
#include "../../3rdparty/nlohmann/json.hpp"

#include "table/strings.h"

#include "../admin_conversion.hpp"

#include "../../safeguards.h"

std::optional<std::string> ScriptEventEnginePreview::GetName()
{
	if (!this->IsEngineValid()) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_ENGINE_NAME, this->engine), {});
}

bool ScriptEventEnginePreview::AcceptPreview()
{
	return ScriptObject::DoPlanned<CMD_WANT_ENGINE_PREVIEW>(nullptr, &openttd_rust_script_engine_preview_accept, this->engine.base());
}

bool ScriptEventCompanyAskMerger::AcceptMerger()
{
	return ScriptObject::DoPlanned<CMD_BUY_COMPANY>(nullptr, &openttd_rust_script_event_accept_merger, static_cast<int32_t>(this->owner));
}

ScriptEventAdminPort::ScriptEventAdminPort(const std::string &json) :
		ScriptEvent(ET_ADMIN_PORT),
		json(json)
{
}


SQInteger ScriptEventAdminPort::GetObject(HSQUIRRELVM vm)
{
	auto json = nlohmann::json::parse(this->json, nullptr, false);

	ScriptAdminConvertFromJSON(json, vm);
	return 1;
}
