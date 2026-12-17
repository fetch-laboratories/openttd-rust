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
#include "../settings_type.h"

#include "../script/squirrel.hpp"
#include "script_scanner.hpp"
#include "script_info.hpp"
#include "script_fatalerror.hpp"

#include "../network/network_content.h"
#include "../3rdparty/md5/md5.h"
#include "../tar_type.h"
#include "../rust/script_scanner_table.h"
#include "../rust/services_ffi.h"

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

struct ScriptFileChecksumCreator : FileScanner {
	MD5Hash md5sum; ///< The final md5sum.
	Subdirectory dir; ///< The directory to look in.

	/**
	 * Initialise the md5sum to be all zeroes,
	 * so we can easily xor the data.
	 */
	ScriptFileChecksumCreator(Subdirectory dir) : dir(dir) {}

	/* Add the file and calculate the md5 sum. */
	bool AddFile(const std::string &filename, size_t, const std::string &) override
	{
		Md5 checksum;
		uint8_t buffer[1024];
		size_t len, size;

		/* Open the file ... */
		auto f = FioFOpenFile(filename, "rb", this->dir, &size);
		if (!f.has_value()) return false;

		/* ... calculate md5sum... */
		while ((len = fread(buffer, 1, (size > sizeof(buffer)) ? sizeof(buffer) : size, *f)) != 0 && size != 0) {
			size -= len;
			checksum.Append(buffer, len);
		}

		MD5Hash tmp_md5sum;
		checksum.Finish(tmp_md5sum);

		/* ... and xor it to the overall md5sum. */
		this->md5sum ^= tmp_md5sum;

		return true;
	}
};

/**
 * The checksum IsSameScript compares: of the script's files in its tar, or of the `.nut` files beside its main script.
 * @param dir The directory to look in.
 * @param tar_file The tar file the script was in, if any.
 * @param main_script The full path of the script.
 * @param[out] md5sum The checksum.
 */
static void ScriptChecksum(Subdirectory dir, std::string_view tar_file, std::string_view main_script, MD5Hash &md5sum)
{
	ScriptFileChecksumCreator checksum(dir);
	const std::string tar_filename{tar_file};
	TarList::iterator iter;
	if (!tar_filename.empty() && (iter = _tar_list[dir].find(tar_filename)) != _tar_list[dir].end()) {
		/* The main script is in a tar file, so find all files that
		 * are in the same tar and add them to the MD5 checksumming. */
		for (const auto &tar : _tar_filelist[dir]) {
			/* Not in the same tar. */
			if (tar.second.tar_filename != iter->first) continue;

			/* Check the extension. */
			auto ext = tar.first.rfind('.');
			if (ext == std::string_view::npos || !StrEqualsIgnoreCase(tar.first.substr(ext), ".nut")) continue;

			checksum.AddFile(tar.first, 0, tar_filename);
		}
	} else {
		/* There'll always be at least 1 path separator character in a script
		 * main script name as the search algorithm requires the main script to
		 * be in a subdirectory of the script directory; so <dir>/<path>/main.nut. */
		std::string path{main_script.substr(0, main_script.find_last_of(PATHSEPCHAR))};
		checksum.Scan(".nut", path);
	}

	md5sum = checksum.md5sum;
}

const OpenTTDScriptScannerServices &GetRustScriptScannerServices()
{
	static const OpenTTDScriptScannerServices services{
		.shared = &GetRustSharedServices(),

		.info_delete = [](ScriptInfo *info) noexcept { delete info; },
		.script_checksum = [](uint8_t dir, OpenTTDByteSpan tar_file, OpenTTDByteSpan main_script, uint8_t (*md5sum)[16]) noexcept {
			MD5Hash result;
			ScriptChecksum(static_cast<Subdirectory>(dir), {reinterpret_cast<const char *>(tar_file.data), tar_file.size}, {reinterpret_cast<const char *>(main_script.data), main_script.size}, result);
			std::copy(result.begin(), result.end(), *md5sum);
		},
	};
	return services;
}

bool ScriptScanner::HasScript(const ContentInfo &ci, bool md5sum)
{
	return openttd_rust_script_scanner_has_script(this->registry.get(), GetRustScriptScannerServices(), &ci, md5sum, to_underlying(this->GetDirectory())) != 0;
}

std::optional<std::string_view> ScriptScanner::FindMainScript(const ContentInfo &ci, bool md5sum)
{
	const OpenTTDScriptInfo *info = openttd_rust_script_scanner_find_main_script(this->registry.get(), GetRustScriptScannerServices(), &ci, md5sum, to_underlying(this->GetDirectory()));
	if (info == nullptr) return std::nullopt;
	return RustBytesView(info->main_script);
}
