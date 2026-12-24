/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_industry.cpp Implementation of ScriptIndustry. */

#include "../../stdafx.h"
#include "script_industry.hpp"
#include "script_text.hpp"
#include "../../industry_cmd.h"
#include "../../string_func.h"
#include "../../strings_func.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ std::optional<std::string> ScriptIndustry::GetName(IndustryID industry_id)
{
	if (!IsValidIndustry(industry_id)) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_INDUSTRY_NAME, industry_id), {});
}

/* static */ bool ScriptIndustry::SetText(IndustryID industry_id, Text *text)
{
	ScriptTextHolder counter(text);
	return ScriptObject::DoPlanned<CMD_INDUSTRY_SET_TEXT>(nullptr, &openttd_rust_script_industry_set_text, industry_id.base(), &counter.input);
}

/* static */ bool ScriptIndustry::SetControlFlags(IndustryID industry_id, SQInteger control_flags)
{
	return ScriptObject::DoPlanned<CMD_INDUSTRY_SET_FLAGS>(nullptr, &openttd_rust_script_industry_set_control_flags, industry_id.base(), control_flags);
}

/* static */ bool ScriptIndustry::SetExclusiveSupplier(IndustryID industry_id, ScriptCompany::CompanyID company_id)
{
	return ScriptObject::DoPlanned<CMD_INDUSTRY_SET_EXCLUSIVITY>(nullptr, &openttd_rust_script_industry_set_exclusive_supplier, industry_id.base(), static_cast<int32_t>(company_id));
}

/* static */ bool ScriptIndustry::SetExclusiveConsumer(IndustryID industry_id, ScriptCompany::CompanyID company_id)
{
	return ScriptObject::DoPlanned<CMD_INDUSTRY_SET_EXCLUSIVITY>(nullptr, &openttd_rust_script_industry_set_exclusive_consumer, industry_id.base(), static_cast<int32_t>(company_id));
}

/* static */ bool ScriptIndustry::SetProductionLevel(IndustryID industry_id, SQInteger prod_level, bool show_news, Text *custom_news)
{
	ScriptTextHolder counter(custom_news);
	return ScriptObject::DoPlanned<CMD_INDUSTRY_SET_PRODUCTION>(nullptr, &openttd_rust_script_industry_set_production_level, industry_id.base(), prod_level, show_news, &counter.input);
}
