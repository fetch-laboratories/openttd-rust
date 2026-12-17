/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_info.hpp ScriptInfo keeps track of all information of a script, like Author, Description, ... */

#ifndef SCRIPT_INFO_HPP
#define SCRIPT_INFO_HPP

#include <squirrel.h>

#include "script_object.hpp"
#include "script_config.hpp"
#include "../rust/script_info_ffi.h"

/** The maximum number of operations for saving or loading the data of a script. */
static const int MAX_SL_OPS             = 100000;
/** The maximum number of operations for initial start of a script. */
static const int MAX_CONSTRUCTOR_OPS    = 100000;
/** Number of operations to create an instance of a script. */
static const int MAX_CREATEINSTANCE_OPS = 100000;
/** Number of operations to get the author and similar information. */
static const int MAX_GET_OPS            =   1000;
/** Maximum number of operations allowed for getting a particular setting. */
static const int MAX_GET_SETTING_OPS    = 100000;

/** All static information from an Script like name, version, etc. Its payload is a Rust record (`script_info.rs`), which the shell creates and frees. */
class ScriptInfo : public SimpleCountedObject {
public:
	explicit ScriptInfo(ScriptInfoKind kind) : record(openttd_rust_script_info_new(this, to_underlying(kind))) {}

	/**
	 * Get the payload of the script.
	 */
	OpenTTDScriptInfo &Record() { return *this->record; }
	const OpenTTDScriptInfo &Record() const { return *this->record; }

	/**
	 * Get the Author of the script.
	 */
	std::string_view GetAuthor() const { return RustBytesView(this->record->author); }

	/**
	 * Get the Name of the script.
	 */
	std::string_view GetName() const { return RustBytesView(this->record->name); }

	/**
	 * Get the 4 character long short name of the script.
	 */
	std::string_view GetShortName() const { return RustBytesView(this->record->short_name); }

	/**
	 * Get the description of the script.
	 */
	std::string_view GetDescription() const { return RustBytesView(this->record->description); }

	/**
	 * Get the version of the script.
	 */
	int GetVersion() const { return this->record->version; }

	/**
	 * Get the last-modified date of the script.
	 */
	std::string_view GetDate() const { return RustBytesView(this->record->date); }

	/**
	 * Get the name of the instance of the script to create.
	 */
	std::string_view GetInstanceName() const { return RustBytesView(this->record->instance_name); }

	/**
	 * Get the website for this script.
	 */
	std::string_view GetURL() const { return RustBytesView(this->record->url); }

	/**
	 * Get the filename of the main.nut script.
	 */
	std::string_view GetMainScript() const { return RustBytesView(this->record->main_script); }

	/**
	 * Get the filename of the tar the script is in.
	 */
	std::string_view GetTarFile() const { return RustBytesView(this->record->tar_file); }

	/**
	 * Check if a given method exists.
	 */
	bool CheckMethod(std::string_view name) const;

	/**
	 * Process the creation of a FileInfo object.
	 */
	static SQInteger Constructor(HSQUIRRELVM vm, ScriptInfo &info);

	/**
	 * Get the scanner which has found this ScriptInfo.
	 */
	virtual class ScriptScanner *GetScanner() { return this->scanner; }

	/**
	 * Get the settings of the Script.
	 */
	bool GetSettings();

	/**
	 * Call a method of the info that returns a string, and cache its result in a field of the record once the call succeeds.
	 */
	bool CallStringMethod(std::string_view method_name, RustVector<uint8_t> &field, int suspend);

	/**
	 * Get the config list for this Script.
	 */
	const ScriptConfigItemList *GetConfigList() const { return &this->record->config_list; }

	/**
	 * Get the description of a certain Script config option.
	 */
	const ScriptConfigItem *GetConfigItem(std::string_view name) const;

	/**
	 * Set a setting.
	 */
	SQInteger AddSetting(HSQUIRRELVM vm);

	/**
	 * Add labels for a setting.
	 */
	SQInteger AddLabels(HSQUIRRELVM vm);

	/**
	 * Get the default value for a setting.
	 */
	int GetSettingDefaultValue(std::string_view name) const;

protected:
	class Squirrel *engine = nullptr; ///< Engine used to register for Squirrel.
	HSQOBJECT SQ_instance{}; ///< The Squirrel instance created for this info.

private:
	struct RecordDeleter { void operator()(OpenTTDScriptInfo *record) const { openttd_rust_script_info_free(record); } };
	std::unique_ptr<OpenTTDScriptInfo, RecordDeleter> record; ///< The script's payload.

	class ScriptScanner *scanner = nullptr; ///< ScriptScanner object that was used to scan this script info.
};

void Script_CreateDummyInfo(HSQUIRRELVM vm, std::string_view type, std::string_view dir);
void Script_CreateDummy(HSQUIRRELVM vm, StringID string, std::string_view type);

#endif /* SCRIPT_INFO_HPP */
