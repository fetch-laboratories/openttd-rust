/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ai_scanner.cpp allows scanning AI scripts */

#include "../stdafx.h"

#include "../script/squirrel_class.hpp"
#include "ai_info.hpp"
#include "ai_scanner.hpp"

#include "../safeguards.h"


AIScannerInfo::AIScannerInfo() : ScriptScanner(ScriptInfoKind::AIInfo) {}

AIScannerInfo::~AIScannerInfo()
{
	/* The dummy AI goes before the base destructor resets the other scripts. */
	openttd_rust_script_scanner_set_dummy_ai(this->registry.get(), GetRustScriptScannerServices(), nullptr);
}

void AIScannerInfo::Initialize()
{
	ScriptScanner::Initialize("AIScanner");

	ScriptAllocatorScope alloc_scope(this->engine.get());

	/* Create the dummy AI */
	this->main_script = "%_dummy";
	Script_CreateDummyInfo(this->engine->GetVM(), "AI", "ai");
}

void AIScannerInfo::SetDummyAI(std::unique_ptr<class AIInfo> &&info)
{
	openttd_rust_script_scanner_set_dummy_ai(this->registry.get(), GetRustScriptScannerServices(), info.release());
}

void AIScannerInfo::RegisterAPI(class Squirrel &engine)
{
	AIInfo::RegisterAPI(engine);
}

AIInfo *AIScannerInfo::SelectRandomAI() const
{
	return static_cast<AIInfo *>(openttd_rust_script_scanner_select_random_ai(this->registry.get()));
}

AIInfo *AIScannerInfo::FindInfo(std::string_view name, int version, bool force_exact_match)
{
	return static_cast<AIInfo *>(openttd_rust_script_scanner_find_info(this->registry.get(), ScriptInfoSpan(name), version, force_exact_match));
}


void AIScannerLibrary::Initialize()
{
	ScriptScanner::Initialize("AIScanner");
}

void AIScannerLibrary::RegisterAPI(class Squirrel &engine)
{
	AILibrary::RegisterAPI(engine);
}

AILibrary *AIScannerLibrary::FindLibrary(std::string_view library, int version)
{
	return static_cast<AILibrary *>(openttd_rust_script_scanner_find_library(this->registry.get(), ScriptInfoSpan(library), version));
}
