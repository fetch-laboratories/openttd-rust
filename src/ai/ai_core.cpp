/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ai_core.cpp Implementation of AI: the facades of the Rust AI core (`ai.rs`). */

#include "../stdafx.h"
#include "ai_scanner.hpp"
#include "ai_instance.hpp"
#include "ai_info.hpp"
#include "ai.hpp"
#include "../script/api/script_object.hpp"
#include "../rust/script_core_ffi.h"

#include "../safeguards.h"

/* static */ bool AI::CanStartNew()
{
	return openttd_rust_ai_can_start_new() != 0;
}

/* static */ void AI::StartNew(CompanyID company)
{
	RustScriptFrame([=](ScriptUnwind *unwind) { openttd_rust_ai_start_new(unwind, company.base()); });
}

/* static */ void AI::Pause(CompanyID company)
{
	openttd_rust_ai_pause(company.base());
}

/* static */ void AI::Unpause(CompanyID company)
{
	openttd_rust_ai_unpause(company.base());
}

/* static */ bool AI::IsPaused(CompanyID company)
{
	return openttd_rust_ai_is_paused(company.base()) != 0;
}

/* static */ void AI::Initialize()
{
	RustScriptFrame([](ScriptUnwind *unwind) { openttd_rust_ai_initialize(unwind); });
}

/* static */ void AI::Uninitialize(bool keepConfig)
{
	RustScriptFrame([=](ScriptUnwind *unwind) { openttd_rust_ai_uninitialize(unwind, keepConfig); });
}

/* static */ void AI::NewEvent(CompanyID company, ScriptEvent *event)
{
	ScriptObjectRef counter(event);
	openttd_rust_ai_new_event(company.base(), event);
}

/* static */ void AI::Save(CompanyID company)
{
	RustScriptFrame([=](ScriptUnwind *unwind) { openttd_rust_ai_save(unwind, company.base()); });
}

/* static */ AIInstance *AI::GetInstance(CompanyID company)
{
	OpenTTDScriptHost *host = RustAICore().companies[company.base()].instance;
	return host == nullptr ? nullptr : static_cast<AIInstance *>(host->instance);
}

/* static */ AIInfo *AI::GetInfo(CompanyID company)
{
	OpenTTDScriptInfo *info = RustAICore().companies[company.base()].info;
	return info == nullptr ? nullptr : static_cast<AIInfo *>(info->shell);
}

/* static */ void AI::GetConsoleList(std::string &output, bool newest_only)
{
	AI::GetScannerInfo()->GetConsoleList(output, newest_only);
}

/* static */ void AI::GetConsoleLibraryList(std::string &output)
{
	AI::GetScannerLibrary()->GetConsoleList(output, true);
}

/* static */ const ScriptInfoList *AI::GetInfoList()
{
	return AI::GetScannerInfo()->GetInfoList();
}

/* static */ const ScriptInfoList *AI::GetUniqueInfoList()
{
	return AI::GetScannerInfo()->GetUniqueInfoList();
}

/* static */ AILibrary *AI::FindLibrary(const std::string &library, int version)
{
	return AI::GetScannerLibrary()->FindLibrary(library, version);
}

/* static */ void AI::Rescan()
{
	RustScriptFrame([](ScriptUnwind *unwind) { openttd_rust_ai_rescan(unwind); });
}

/**
 * Check whether we have an AI (library) with the exact characteristics as ci.
 * @param ci the characteristics to search on (shortname and md5sum)
 * @param md5sum whether to check the MD5 checksum
 * @return true iff we have an AI (library) matching.
 */
/* static */ bool AI::HasAI(const ContentInfo &ci, bool md5sum)
{
	return AI::GetScannerInfo()->HasScript(ci, md5sum);
}

/* static */ bool AI::HasAILibrary(const ContentInfo &ci, bool md5sum)
{
	return AI::GetScannerLibrary()->HasScript(ci, md5sum);
}

/* static */ AIScannerInfo *AI::GetScannerInfo()
{
	return static_cast<AIScannerInfo *>(RustAICore().scanner_info);
}

/* static */ AIScannerLibrary *AI::GetScannerLibrary()
{
	return static_cast<AIScannerLibrary *>(RustAICore().scanner_library);
}
