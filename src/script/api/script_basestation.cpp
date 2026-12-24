/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_basestation.cpp Implementation of ScriptBaseStation. */

#include "../../stdafx.h"
#include "script_basestation.hpp"
#include "../../station_base.h"
#include "../../string_func.h"
#include "../../strings_func.h"
#include "../../station_cmd.h"
#include "../../waypoint_cmd.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ std::optional<std::string> ScriptBaseStation::GetName(StationID station_id)
{
	if (!IsValidBaseStation(station_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(::Station::IsValidID(station_id) ? STR_STATION_NAME : STR_WAYPOINT_NAME, station_id), {});
}

/* static */ bool ScriptBaseStation::SetName(StationID station_id, Text *name)
{
	ScriptTextHolder counter(name);
	/* The command is picked before the body runs: only this DoPlanned reads a long name from the plan's spill vector. */
	if (::Station::IsValidID(station_id)) {
		return ScriptObject::DoPlanned<CMD_RENAME_STATION>(nullptr, &openttd_rust_script_base_station_set_name, station_id.base(), &counter.input);
	} else {
		return ScriptObject::DoPlanned<CMD_RENAME_WAYPOINT>(nullptr, &openttd_rust_script_base_station_set_name, station_id.base(), &counter.input);
	}
}
