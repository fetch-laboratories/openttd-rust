/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_industrytype.cpp Implementation of ScriptIndustryType. */

#include "../../stdafx.h"
#include "script_industrytype.hpp"
#include "../../industry_cmd.h"
#include "../../industrytype.h"
#include "../../string_func.h"
#include "../../strings_func.h"

#include "../../safeguards.h"

/* static */ std::optional<std::string> ScriptIndustryType::GetName(IndustryType industry_type)
{
	if (!IsValidIndustryType(industry_type)) return std::nullopt;

	return ::StrMakeValid(::GetString(::GetIndustrySpec(industry_type)->name), {});
}

/* static */ ScriptList *ScriptIndustryType::GetProducedCargo(IndustryType industry_type)
{
	if (!IsValidIndustryType(industry_type)) return nullptr;

	ScriptList *list = new ScriptList();
	openttd_rust_script_industrytype_get_produced_cargo(list->GetRustListOwner(), industry_type);
	return list;
}

/* static */ ScriptList *ScriptIndustryType::GetAcceptedCargo(IndustryType industry_type)
{
	if (!IsValidIndustryType(industry_type)) return nullptr;

	ScriptList *list = new ScriptList();
	openttd_rust_script_industrytype_get_accepted_cargo(list->GetRustListOwner(), industry_type);
	return list;
}

/* static */ bool ScriptIndustryType::BuildIndustry(IndustryType industry_type, TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_BUILD_INDUSTRY>(nullptr, &openttd_rust_script_industrytype_build_industry, industry_type, tile.base());
}

/* static */ bool ScriptIndustryType::ProspectIndustry(IndustryType industry_type)
{
	return ScriptObject::DoPlanned<CMD_BUILD_INDUSTRY>(nullptr, &openttd_rust_script_industrytype_prospect_industry, industry_type);
}
