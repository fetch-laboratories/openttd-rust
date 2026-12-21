/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_news.cpp Implementation of ScriptNews. */

#include "../../stdafx.h"
#include "script_news.hpp"
#include "script_text.hpp"
#include "../../news_cmd.h"
#include "../../rust/script_news_ffi.h"

#include "../../safeguards.h"

/* static */ bool ScriptNews::Create(NewsType type, Text *text, ScriptCompany::CompanyID company, NewsReferenceType ref_type, SQInteger reference)
{
	ScriptObjectRef counter(text);

	OpenTTDScriptTextInput input = text == nullptr ? OpenTTDScriptTextInput{} : text->GetTextInput();
	return ScriptObject::DoPlanned<CMD_CUSTOM_NEWS_ITEM>(nullptr, &openttd_rust_script_news_create, &input, type, company, ref_type, reference);
}
