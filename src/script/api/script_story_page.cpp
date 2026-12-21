/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_story_page.cpp Implementation of ScriptStoryPage. */

#include "../../stdafx.h"
#include "script_story_page.hpp"
#include "script_text.hpp"
#include "../script_instance.hpp"
#include "../../story_base.h"
#include "../../story_cmd.h"
#include "../../rust/script_story_page_ffi.h"

#include "../../safeguards.h"

/* static */ bool ScriptStoryPage::IsValidStoryPage(StoryPageID story_page_id)
{
	return openttd_rust_script_story_page_is_valid_story_page(&GetRustScriptHostServices(), story_page_id.base()) != 0;
}

/* static */ bool ScriptStoryPage::IsValidStoryPageElement(StoryPageElementID story_page_element_id)
{
	return openttd_rust_script_story_page_is_valid_story_page_element(&GetRustScriptHostServices(), story_page_element_id.base()) != 0;
}

/* static */ bool ScriptStoryPage::IsValidStoryPageElementType(StoryPageElementType type)
{
	return openttd_rust_script_story_page_is_valid_story_page_element_type(type) != 0;
}

/* static */ StoryPageID ScriptStoryPage::New(ScriptCompany::CompanyID company, Text *title)
{
	ScriptTextHolder counter(title);
	if (!ScriptObject::DoPlanned<CMD_CREATE_STORY_PAGE>(&ScriptInstance::DoCommandReturnStoryPageID, &openttd_rust_script_story_page_new, company, &counter.input)) return STORY_PAGE_INVALID;

	/* In case of test-mode, we return StoryPageID 0 */
	return StoryPageID::Begin();
}

/* static */ StoryPageElementID ScriptStoryPage::NewElement(StoryPageID story_page_id, StoryPageElementType type, SQInteger reference, Text *text)
{
	ScriptTextHolder counter(text);
	if (!ScriptObject::DoPlanned<CMD_CREATE_STORY_PAGE_ELEMENT>(&ScriptInstance::DoCommandReturnStoryPageElementID, &openttd_rust_script_story_page_new_element, story_page_id.base(), type, reference, &counter.input)) return STORY_PAGE_ELEMENT_INVALID;

	/* In case of test-mode, we return StoryPageElementID 0 */
	return StoryPageElementID::Begin();
}

/* static */ bool ScriptStoryPage::UpdateElement(StoryPageElementID story_page_element_id, SQInteger reference, Text *text)
{
	ScriptTextHolder counter(text);
	return ScriptObject::DoPlanned<CMD_UPDATE_STORY_PAGE_ELEMENT>(nullptr, &openttd_rust_script_story_page_update_element, story_page_element_id.base(), reference, &counter.input);
}

/* static */ SQInteger ScriptStoryPage::GetPageSortValue(StoryPageID story_page_id)
{
	return openttd_rust_script_story_page_get_page_sort_value(&GetRustScriptHostServices(), story_page_id.base());
}

/* static */ SQInteger ScriptStoryPage::GetPageElementSortValue(StoryPageElementID story_page_element_id)
{
	return openttd_rust_script_story_page_get_page_element_sort_value(&GetRustScriptHostServices(), story_page_element_id.base());
}

/* static */ bool ScriptStoryPage::SetTitle(StoryPageID story_page_id, Text *title)
{
	ScriptTextHolder counter(title);
	return ScriptObject::DoPlanned<CMD_SET_STORY_PAGE_TITLE>(nullptr, &openttd_rust_script_story_page_set_title, story_page_id.base(), &counter.input);
}

/* static */ ScriptCompany::CompanyID ScriptStoryPage::GetCompany(StoryPageID story_page_id)
{
	return static_cast<ScriptCompany::CompanyID>(openttd_rust_script_story_page_get_company(&GetRustScriptHostServices(), story_page_id.base()));
}

/* static */ ScriptDate::Date ScriptStoryPage::GetDate(StoryPageID story_page_id)
{
	return static_cast<ScriptDate::Date>(openttd_rust_script_story_page_get_date(&GetRustScriptHostServices(), story_page_id.base()));
}

/* static */ bool ScriptStoryPage::SetDate(StoryPageID story_page_id, ScriptDate::Date date)
{
	return ScriptObject::DoPlanned<CMD_SET_STORY_PAGE_DATE>(nullptr, &openttd_rust_script_story_page_set_date, story_page_id.base(), date);
}


/* static */ bool ScriptStoryPage::Show(StoryPageID story_page_id)
{
	return ScriptObject::DoPlanned<CMD_SHOW_STORY_PAGE>(nullptr, &openttd_rust_script_story_page_show, story_page_id.base());
}

/* static */ bool ScriptStoryPage::Remove(StoryPageID story_page_id)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_STORY_PAGE>(nullptr, &openttd_rust_script_story_page_remove, story_page_id.base());
}

/* static */ bool ScriptStoryPage::RemoveElement(StoryPageElementID story_page_element_id)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_STORY_PAGE_ELEMENT>(nullptr, &openttd_rust_script_story_page_remove_element, story_page_element_id.base());
}

/* static */ bool ScriptStoryPage::IsValidStoryPageButtonColour(StoryPageButtonColour colour)
{
	return ::IsValidColours((::Colours)colour);
}

/* static */ bool ScriptStoryPage::IsValidStoryPageButtonFlags(StoryPageButtonFlags flags)
{
	return openttd_rust_script_story_page_is_valid_story_page_button_flags(flags) != 0;
}

/* static */ bool ScriptStoryPage::IsValidStoryPageButtonCursor(StoryPageButtonCursor cursor)
{
	return ::IsValidStoryPageButtonCursor((::StoryPageButtonCursor)cursor);
}

/* static */ ScriptStoryPage::StoryPageButtonFormatting ScriptStoryPage::MakePushButtonReference(StoryPageButtonColour colour, StoryPageButtonFlags flags)
{
	return openttd_rust_script_story_page_make_push_button_reference(colour, flags);
}

/* static */ ScriptStoryPage::StoryPageButtonFormatting ScriptStoryPage::MakeTileButtonReference(StoryPageButtonColour colour, StoryPageButtonFlags flags, StoryPageButtonCursor cursor)
{
	return openttd_rust_script_story_page_make_tile_button_reference(colour, flags, cursor);
}

/* static */ ScriptStoryPage::StoryPageButtonFormatting ScriptStoryPage::MakeVehicleButtonReference(StoryPageButtonColour colour, StoryPageButtonFlags flags, StoryPageButtonCursor cursor, ScriptVehicle::VehicleType vehtype)
{
	return openttd_rust_script_story_page_make_vehicle_button_reference(colour, flags, cursor, vehtype);
}
