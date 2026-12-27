/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_gamesettings.cpp Implementation of ScriptGameSettings. */

#include "../../stdafx.h"
#include "script_gamesettings.hpp"
#include "../../command_type.h"
#include "../../settings_cmd.h"
#include "../../rust/script_host_ffi.h"
#include "../../rust/string_services.h"

#include "../../safeguards.h"

/* static */ bool ScriptGameSettings::IsValid(const std::string &setting)
{
	return openttd_rust_script_game_settings_is_valid(RustByteSpan(setting)) != 0;
}

/* static */ SQInteger ScriptGameSettings::GetValue(const std::string &setting)
{
	return openttd_rust_script_game_settings_get_value(RustByteSpan(setting));
}

/* static */ bool ScriptGameSettings::SetValue(const std::string &setting, SQInteger value)
{
	return ScriptObject::DoPlanned<CMD_CHANGE_SETTING>(nullptr, &openttd_rust_script_game_settings_set_value, RustByteSpan(setting), value);
}
