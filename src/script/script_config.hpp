/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_config.hpp ScriptConfig stores the configuration settings of every Script. */

#ifndef SCRIPT_CONFIG_HPP
#define SCRIPT_CONFIG_HPP

#include "../company_type.h"
#include "../textfile_gui.h"
#include "script_instance.hpp"
#include "../rust/script_info_ffi.h"
#include <cstring>
#include <new>

/** Maximum of 10 digits for MIN / MAX_INT32, 1 for the sign and 1 for '\0'. */
static const int INT32_DIGITS_WITH_SIGN_AND_TERMINATION = 10 + 1 + 1;

/** Flags for Script settings. */
enum class ScriptConfigFlag : uint8_t {
	/* Unused flag 0x1. */
	Boolean   = 1, ///< This value is a boolean (either 0 (false) or 1 (true) ).
	InGame    = 2, ///< This setting can be changed while the Script is running.
	Developer = 3, ///< This setting will only be visible when the Script development tools are active.
};

using ScriptConfigFlags = EnumBitSet<ScriptConfigFlag, uint8_t>;

/** Info about a single Script setting: a Rust record (`script_config.rs`), read in place. Its flags are the base of a #ScriptConfigFlags, and its labels are ordered by value. */
using ScriptConfigItem = OpenTTDScriptConfigItem;

std::string GetString(const ScriptConfigItem &config_item, int value);
TextColour GetColour(const ScriptConfigItem &config_item);
const OpenTTDScriptConfigLabel *FindLabel(const ScriptConfigItem &config_item, int value);

using ScriptConfigItemList = RustVector<ScriptConfigItem>; ///< List of ScriptConfig items.

/**
 * Script settings: a view of a Rust record (`script_config.rs`), which a Rust slot owns. Neither
 * this class nor its subclasses add members, so they keep the record's layout; C++ never creates,
 * copies or destroys one.
 */
class ScriptConfig : public OpenTTDScriptConfig {
public:
	/**
	 * Set another Script to be loaded in this slot.
	 * @param name The name of the Script.
	 * @param version The version of the Script to load, or -1 of latest.
	 * @param force_exact_match If true try to find the exact same version
	 *   as specified. If false any compatible version is ok.
	 */
	void Change(std::optional<std::string_view> name, int version = -1, bool force_exact_match = false) { openttd_rust_script_config_change(this, ScriptInfoSpan(name.value_or(std::string_view{})), name.has_value(), version, force_exact_match); }

	/**
	 * Get the ScriptInfo linked to this ScriptConfig.
	 */
	class ScriptInfo *GetInfo() const { return this->info == nullptr ? nullptr : this->info->shell; }

	/**
	 * Get the config list for this ScriptConfig.
	 */
	const ScriptConfigItemList *GetConfigList()
	{
		if (this->info != nullptr) return &this->info->config_list;
		/* A config without a Script has no settings. */
		static const ScriptConfigItemList empty{};
		return &empty;
	}

	/**
	 * Where to get the config from, either default (depends on current game
	 * mode) or force either newgame or normal
	 */
	enum ScriptSettingSource : uint8_t {
		SSS_DEFAULT,       ///< Get the Script config from the current game mode
		SSS_FORCE_NEWGAME, ///< Get the newgame Script config
		SSS_FORCE_GAME,    ///< Get the Script config from the current game
	};

	/**
	 * As long as the default of a setting has not been changed, the value of
	 * the setting is not stored. This to allow changing the difficulty setting
	 * without having to reset the script's config. However, when a setting may
	 * not be changed in game, we must "anchor" this value to what the setting
	 * would be at the time of starting. Otherwise changing the difficulty
	 * setting would change the setting's value (which isn't allowed).
	 */
	void AnchorUnchangeableSettings() { openttd_rust_script_config_anchor_unchangeable_settings(this); }

	/**
	 * Get the value of a setting for this config. It might fallback to its
	 *  'info' to find the default value (if not set or if not-custom difficulty
	 *  level).
	 * @return The (default) value of the setting, or -1 if the setting was not
	 *  found.
	 */
	int GetSetting(std::string_view name) const { return openttd_rust_script_config_get_setting(this, ScriptInfoSpan(name)); }

	/**
	 * Set the value of a setting for this config.
	 */
	void SetSetting(std::string_view name, int value) { openttd_rust_script_config_set_setting(this, ScriptInfoSpan(name), value); }

	/**
	 * Reset only editable and visible settings to their default value.
	 */
	void ResetEditableSettings(bool yet_to_start);

	/**
	 * Is this config attached to an Script? In other words, is there a Script
	 *  that is assigned to this slot.
	 */
	bool HasScript() const { return this->info != nullptr; }

	/**
	 * Get the name of the Script.
	 */
	std::string_view GetName() const { return RustBytesView(this->name); }

	/**
	 * Get the version of the Script.
	 */
	int GetVersion() const { return this->version; }

	/**
	 * Convert a string which is stored in the config file or savegames to
	 *  custom settings of this Script.
	 */
	void StringToSettings(std::string_view value) { openttd_rust_script_config_string_to_settings(this, ScriptInfoSpan(value)); }

	/**
	 * Convert the custom settings to a string that can be stored in the config
	 *  file or savegames.
	 */
	std::string SettingsToString() const
	{
		std::string result;
		openttd_rust_script_config_settings_to_string(this, &result);
		return result;
	}

	/**
	 * Search a textfile file next to this script.
	 * @param type The type of the textfile to search for.
	 * @param slot #CompanyID to check status of.
	 * @return The filename for the textfile.
	 */
	std::optional<std::string> GetTextfile(TextfileType type, CompanyID slot) const;

	void SetToLoadData(ScriptInstance::ScriptData *data);
	ScriptInstance::ScriptData *GetToLoadData() { return reinterpret_cast<ScriptInstance::ScriptData *>(this->to_load_data); }
};

static_assert(std::is_trivially_copyable_v<ScriptConfig> && std::is_trivially_destructible_v<ScriptConfig>);
static_assert(sizeof(ScriptConfig) == sizeof(OpenTTDScriptConfig) && alignof(ScriptConfig) == alignof(OpenTTDScriptConfig));

/**
 * The view of type \a T over a record a Rust slot owns. The record's storage comes from a Rust
 * allocation, in which C++ sees no object created; `std::memmove` implicitly creates the
 * implicit-lifetime view there and keeps the record's bytes ([intro.object], [cstring.syn]).
 * Each C++ entry that receives a slot's record passes it through here.
 * @param record The record, or nullptr.
 * @return The view, or nullptr.
 */
template <class T>
T *ScriptConfigView(OpenTTDScriptConfig *record)
{
	static_assert(std::is_base_of_v<OpenTTDScriptConfig, T> && std::is_trivially_copyable_v<T> && std::is_trivially_destructible_v<T>);
	static_assert(sizeof(T) == sizeof(OpenTTDScriptConfig) && alignof(T) == alignof(OpenTTDScriptConfig));
	if (record == nullptr) return nullptr;
	/* The one call of std::memmove that safeguards.h, included before this header by some files, would refuse. */
#pragma push_macro("memmove")
#undef memmove
	return std::launder(static_cast<T *>(std::memmove(record, record, sizeof(T))));
#pragma pop_macro("memmove")
}

#endif /* SCRIPT_CONFIG_HPP */
