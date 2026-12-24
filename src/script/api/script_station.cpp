/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_station.cpp Implementation of ScriptStation. */

#include "../../stdafx.h"
#include "script_station.hpp"
#include "../../station_cmd.h"

#include "../../safeguards.h"

/* static */ bool ScriptStation::OpenCloseAirport(StationID station_id)
{
	return ScriptObject::DoPlanned<CMD_OPEN_CLOSE_AIRPORT>(nullptr, &openttd_rust_script_station_open_close_airport, station_id.base());
}
