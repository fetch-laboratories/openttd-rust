/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_scanner.cpp Allows scanning for scripts. */

#include "../stdafx.h"
#include "../debug.h"
#include "../string_func.h"

#include "../script/squirrel.hpp"
#include "script_scanner.hpp"
#include "script_info.hpp"
#include "script_fatalerror.hpp"

#include "../network/network_content.h"
#include "../ai/ai_scanner.hpp"
#include "../game/game_scanner.hpp"
#include "../fileio_func.h"
#include "../rust/services_ffi.h"
#include "../rust/service_table_check.hpp"
#include "abi-table-script_scanner.h"
#include "abi-visit-OpenTTDScriptScannerServices.hpp"

#include "../safeguards.h"

bool ScriptScanner::AddFile(const std::string &filename, size_t, const std::string &tar_filename)
{
	this->main_script = filename;
	this->tar_file = tar_filename;

	auto p = this->main_script.find_last_of(PATHSEPCHAR);
	this->main_script.erase(p != std::string::npos ? p + 1 : 0);
	this->main_script += "main.nut";

	if (!FioCheckFileExists(filename, this->subdir) || !FioCheckFileExists(this->main_script, this->subdir)) return false;

	this->ResetEngine();
	try {
		this->engine->LoadScript(filename);
	} catch (Script_FatalError &e) {
		Debug(script, 0, "Fatal error '{}' when trying to load the script '{}'.", e.GetErrorMessage(), filename);
		return false;
	}
	return true;
}

ScriptScanner::ScriptScanner(ScriptInfoKind kind) : registry(openttd_rust_script_scanner_new(to_underlying(kind))) {}

void ScriptScanner::ResetEngine()
{
	this->engine->Reset();
	this->engine->SetGlobalPointer(this);
	this->RegisterAPI(*this->engine);
}

void ScriptScanner::Initialize(std::string_view name)
{
	this->engine = std::make_unique<Squirrel>(name);

	this->RescanDir();

	this->ResetEngine();
}

ScriptScanner::~ScriptScanner()
{
	this->Reset();
}

void ScriptScanner::RescanDir()
{
	/* Forget about older scans */
	this->Reset();

	/* Scan for scripts */
	this->Scan(this->GetFileName(), this->GetDirectory());
}

void ScriptScanner::Reset()
{
	openttd_rust_script_scanner_reset(this->registry.get(), GetRustScriptScannerServices());
}

void ScriptScanner::RegisterScript(std::unique_ptr<ScriptInfo> &&info)
{
	/* A script the registry refuses stays with the caller's pointer, which destroys it. */
	if (openttd_rust_script_scanner_register_script(this->registry.get(), GetRustScriptScannerServices(), &info->Record()) != 0) info.release();
}

/**
 * `std::make_unique<T>()` stored in the slot, then its `Initialize`, which scans: what that
 * raises goes to the unwind slot, and the published scanner and the scripts registered stay.
 * @param unwind The caller's exception slot.
 * @param slot The core's scanner slot.
 * @return Whether it returned without raising.
 */
template <typename T>
static uint8_t NewScanner(ScriptUnwind *unwind, ScriptScanner **slot) noexcept
{
	try {
		T *scanner = new T();
		*slot = scanner;
		scanner->Initialize();
	} catch (...) {
		*reinterpret_cast<std::exception_ptr *>(unwind) = std::current_exception();
		return false;
	}
	return true;
}

const OpenTTDScriptScannerServices &GetRustScriptScannerServices() noexcept
{
	static const OpenTTDScriptScannerServices services{
		.ai_scanner_info_new = NewScanner<AIScannerInfo>,
		.ai_scanner_library_new = NewScanner<AIScannerLibrary>,
		.game_scanner_info_new = NewScanner<GameScannerInfo>,
		.game_scanner_library_new = NewScanner<GameScannerLibrary>,
		.info_delete = [](ScriptInfo *info) noexcept { delete info; },
		.rescan_dir = [](ScriptUnwind *unwind, ScriptScanner *scanner) noexcept -> uint8_t {
			try {
				scanner->RescanDir();
			} catch (...) {
				*reinterpret_cast<std::exception_ptr *>(unwind) = std::current_exception();
				return false;
			}
			return true;
		},
		.scanner_delete = [](ScriptScanner *scanner) noexcept { delete scanner; },
		.shared = &GetRustSharedServices(),
	};
	return services;
}

bool CheckAbi_script_scanner() { return AbiServicesComplete(GetRustScriptScannerServices()); }

std::optional<std::string_view> ScriptScanner::FindMainScript(const ContentInfo &ci, bool md5sum)
{
	const OpenTTDScriptInfo *info = openttd_rust_script_scanner_find_main_script(this->registry.get(), &ci, md5sum);
	if (info == nullptr) return std::nullopt;
	return RustBytesView(info->main_script);
}
