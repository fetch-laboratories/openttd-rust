/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_sign.cpp Implementation of ScriptSign. */

#include "../../stdafx.h"
#include "script_sign.hpp"
#include "script_text.hpp"
#include "../script_instance.hpp"
#include "../../string_func.h"
#include "../../strings_func.h"
#include "../../signs_cmd.h"
#include "../../rust/script_sign_ffi.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ bool ScriptSign::IsValidSign(SignID sign_id)
{
	return openttd_rust_script_sign_is_valid_sign(&GetRustScriptHostServices(), sign_id.base()) != 0;
}

/* static */ ScriptCompany::CompanyID ScriptSign::GetOwner(SignID sign_id)
{
	return static_cast<ScriptCompany::CompanyID>(openttd_rust_script_sign_get_owner(&GetRustScriptHostServices(), sign_id.base()));
}

/* static */ bool ScriptSign::SetName(SignID sign_id, Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_RENAME_SIGN>(nullptr, &openttd_rust_script_sign_set_name, sign_id.base(), &counter.input);
}

/* static */ std::optional<std::string> ScriptSign::GetName(SignID sign_id)
{
	if (!IsValidSign(sign_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_SIGN_NAME, sign_id), {});
}

/* static */ TileIndex ScriptSign::GetLocation(SignID sign_id)
{
	return TileIndex{openttd_rust_script_sign_get_location(&GetRustScriptHostServices(), sign_id.base())};
}

/* static */ bool ScriptSign::RemoveSign(SignID sign_id)
{
	return ScriptObject::DoPlanned<CMD_RENAME_SIGN>(nullptr, &openttd_rust_script_sign_remove_sign, sign_id.base());
}

/* static */ SignID ScriptSign::BuildSign(TileIndex location, Text *name)
{
	ScriptTextHolder counter(name);
	if (!ScriptObject::DoPlanned<CMD_PLACE_SIGN>(&ScriptInstance::DoCommandReturnSignID, &openttd_rust_script_sign_build_sign, location.base(), &counter.input)) return SignID::Invalid();

	/* In case of test-mode, we return SignID 0 */
	return SignID::Begin();
}
