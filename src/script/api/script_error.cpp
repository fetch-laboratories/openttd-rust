/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_error.cpp Implementation of ScriptError. */

#include "../../stdafx.h"
#include "script_error.hpp"
#include "../../string_func.h"
#include "../../rust/script_host_ffi.h"

#include "../../safeguards.h"

/* The maps and StringToError are Rust's (`script_error.rs`). */

/* static */ ScriptErrorType ScriptError::GetLastError()
{
	return ScriptObject::GetLastError();
}

/* static */ std::optional<std::string> ScriptError::GetLastErrorString()
{
	OpenTTDByteSpan message = openttd_rust_script_error_last_string();
	return std::string{reinterpret_cast<const char *>(message.data), message.size};
}

/* static */ void ScriptError::RegisterErrorMap(StringID internal_string_id, ScriptErrorType ai_error_msg)
{
	openttd_rust_script_error_register_map(internal_string_id.base(), ai_error_msg);
}

/* static */ void ScriptError::RegisterErrorMapString(ScriptErrorType ai_error_msg, std::string_view message)
{
	openttd_rust_script_error_register_map_string(ai_error_msg, {reinterpret_cast<const uint8_t *>(message.data()), message.size()});
}

/* static */ ScriptError::ErrorCategories ScriptError::GetErrorCategory()
{
	return (ScriptError::ErrorCategories)(GetLastError() >> (uint)ERR_CAT_BIT_SIZE);
}
