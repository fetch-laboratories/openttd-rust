/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_league.cpp Implementation of ScriptLeagueTable. */

#include "../../stdafx.h"

#include "script_league.hpp"

#include "../script_instance.hpp"
#include "script_text.hpp"
#include "../../league_cmd.h"
#include "../../rust/script_league_ffi.h"

#include "../../safeguards.h"


/* static */ bool ScriptLeagueTable::IsValidLeagueTable(LeagueTableID table_id)
{
	return openttd_rust_script_league_is_valid_league_table(&GetRustScriptHostServices(), table_id.base()) != 0;
}

/* static */ LeagueTableID ScriptLeagueTable::New(Text *title, Text *header, Text *footer)
{
	ScriptTextHolder title_counter(title);
	ScriptTextHolder header_counter(header);
	ScriptTextHolder footer_counter(footer);
	if (!ScriptObject::DoPlanned<CMD_CREATE_LEAGUE_TABLE>(&ScriptInstance::DoCommandReturnLeagueTableID, &openttd_rust_script_league_new, &title_counter.input, &header_counter.input, &footer_counter.input)) return LEAGUE_TABLE_INVALID;

	/* In case of test-mode, we return LeagueTableID 0 */
	return LeagueTableID::Begin();
}

/* static */ bool ScriptLeagueTable::IsValidLeagueTableElement(LeagueTableElementID element_id)
{
	return openttd_rust_script_league_is_valid_league_table_element(&GetRustScriptHostServices(), element_id.base()) != 0;
}

/* static */ LeagueTableElementID ScriptLeagueTable::NewElement(LeagueTableID table, SQInteger rating, ScriptCompany::CompanyID company, Text *text, Text *score, LinkType link_type, SQInteger link_target)
{
	ScriptTextHolder text_counter(text);
	ScriptTextHolder score_counter(score);
	if (!ScriptObject::DoPlanned<CMD_CREATE_LEAGUE_TABLE_ELEMENT>(&ScriptInstance::DoCommandReturnLeagueTableElementID, &openttd_rust_script_league_new_element, table.base(), rating, company, &text_counter.input, &score_counter.input, link_type, link_target)) return LEAGUE_TABLE_ELEMENT_INVALID;

	/* In case of test-mode, we return LeagueTableElementID 0 */
	return LeagueTableElementID::Begin();
}

/* static */ bool ScriptLeagueTable::UpdateElementData(LeagueTableElementID element, ScriptCompany::CompanyID company, Text *text, LinkType link_type, SQInteger link_target)
{
	ScriptTextHolder text_counter(text);
	return ScriptObject::DoPlanned<CMD_UPDATE_LEAGUE_TABLE_ELEMENT_DATA>(nullptr, &openttd_rust_script_league_update_element_data, element.base(), company, &text_counter.input, link_type, link_target);
}

/* static */ bool ScriptLeagueTable::UpdateElementScore(LeagueTableElementID element, SQInteger rating, Text *score)
{
	ScriptTextHolder score_counter(score);
	return ScriptObject::DoPlanned<CMD_UPDATE_LEAGUE_TABLE_ELEMENT_SCORE>(nullptr, &openttd_rust_script_league_update_element_score, element.base(), rating, &score_counter.input);
}

/* static */ bool ScriptLeagueTable::RemoveElement(LeagueTableElementID element)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_LEAGUE_TABLE_ELEMENT>(nullptr, &openttd_rust_script_league_remove_element, element.base());
}
