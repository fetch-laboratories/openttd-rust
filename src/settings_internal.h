/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file settings_internal.h Functions and types used internally for the settings configurations. */

#ifndef SETTINGS_INTERNAL_H
#define SETTINGS_INTERNAL_H

#include "core/enum_type.hpp"
#include "strings_type.h"
#include "rust/settings_ffi.h"
#include "rust/string_services.h"

enum class SettingFlag : uint8_t {
	GuiZeroIsSpecial, ///< A value of zero is possible and has a custom string (the one after "strval").
	GuiDropdown, ///< The value represents a limited number of string-options (internally integer) presented as dropdown.
	GuiCurrency, ///< The number represents money, so when reading value multiply by exchange rate.
	NetworkOnly, ///< This setting only applies to network games.
	NoNetwork, ///< This setting does not apply to network games; it may not be changed during the game.
	NewgameOnly, ///< This setting cannot be changed in a game.
	SceneditToo, ///< This setting can be changed in the scenario editor (only makes sense when SettingFlag::NewgameOnly is set).
	SceneditOnly, ///< This setting can only be changed in the scenario editor.
	PerCompany, ///< This setting can be different for each company (saved in company struct).
	NotInSave, ///< Do not save with savegame, basically client-based.
	NotInConfig, ///< Do not save to config file.
	NoNetworkSync, ///< Do not synchronize over network (but it is saved if SettingFlag::NotInSave is not set).
	Sandbox, ///< This setting is a sandbox setting.
};
using SettingFlags = EnumBitSet<SettingFlag, uint16_t>;

/**
 * A SettingCategory defines a grouping of the settings.
 * The group #SC_BASIC is intended for settings which also a novice player would like to change and is able to understand.
 * The group #SC_ADVANCED is intended for settings which an experienced player would like to use. This is the case for most settings.
 * Finally #SC_EXPERT settings only few people want to see in rare cases.
 * The grouping is meant to be inclusive, i.e. all settings in #SC_BASIC also will be included
 * in the set of settings in #SC_ADVANCED. The group #SC_EXPERT contains all settings.
 */
enum SettingCategory : uint8_t {
	SC_NONE = 0,

	/* Filters for the list */
	SC_BASIC_LIST      = 1 << 0,    ///< Settings displayed in the list of basic settings.
	SC_ADVANCED_LIST   = 1 << 1,    ///< Settings displayed in the list of advanced settings.
	SC_EXPERT_LIST     = 1 << 2,    ///< Settings displayed in the list of expert settings.

	/* Setting classification */
	SC_BASIC           = SC_BASIC_LIST | SC_ADVANCED_LIST | SC_EXPERT_LIST,  ///< Basic settings are part of all lists.
	SC_ADVANCED        = SC_ADVANCED_LIST | SC_EXPERT_LIST,                  ///< Advanced settings are part of advanced and expert list.
	SC_EXPERT          = SC_EXPERT_LIST,                                     ///< Expert settings can only be seen in the expert list.

	SC_END,
};

/**
 * Type of settings for filtering.
 */
enum SettingType : uint8_t {
	ST_GAME,      ///< Game setting.
	ST_COMPANY,   ///< Company setting.
	ST_CLIENT,    ///< Client setting.

	ST_ALL,       ///< Used in setting filter to match all types.
};

/** The class of a descriptor. */
enum class OpenTTDSettingKind : uint8_t {
	Int,    ///< An IntSettingDesc that is no Boolean.
	Bool,   ///< A Boolean IntSettingDesc.
	String, ///< A StringSettingDesc.
	List,   ///< A list, of which C++ reads nothing.
};

#include "abi-record-setting_desc.h"

/* A descriptor is a row of a table that Rust owns (settings.rs, settings_internal.rs); these classes add no member. */

/** Properties of config file settings. */
struct SettingDesc : OpenTTDSettingDesc {
	SettingDesc(const SettingDesc &) = delete;

	bool IsEditable(bool do_command = false) const { return openttd_rust_setting_is_editable(*this, do_command) != 0; }
	SettingType GetType() const { return openttd_rust_setting_get_type(*this); }

	/**
	 * Check whether this setting is an integer type setting.
	 * @return True when the underlying type is an integer.
	 */
	bool IsIntSetting() const { return this->kind == OpenTTDSettingKind::Int || this->kind == OpenTTDSettingKind::Bool; }

	/**
	 * Check whether this setting is an string type setting.
	 * @return True when the underlying type is a string.
	 */
	bool IsStringSetting() const { return this->kind == OpenTTDSettingKind::String; }

	inline const struct IntSettingDesc *AsIntSetting() const;
	inline const struct StringSettingDesc *AsStringSetting() const;
};

/** Base integer type, including boolean, settings. Only these are shown in the settings UI. */
struct IntSettingDesc : SettingDesc {
	StringID GetTitle() const { return openttd_rust_setting_get_title(*this); }
	StringID GetHelp() const { return openttd_rust_setting_get_help(*this); }
	std::pair<StringParameter, StringParameter> GetValueParams(int32_t value) const
	{
		OpenTTDSettingValueParams params = openttd_rust_setting_get_value_params(*this, value);
		return {params.str, params.has_value ? StringParameter(params.value) : StringParameter{}};
	}
	int32_t GetDefaultValue() const { return openttd_rust_setting_get_default_value(*this); }
	std::tuple<int32_t, uint32_t> GetRange() const
	{
		OpenTTDSettingRange range = openttd_rust_setting_get_range(*this);
		return {range.min, range.max};
	}

	/**
	 * Check whether this setting is a boolean type setting.
	 * @return True when the underlying type is an integer.
	 */
	bool IsBoolSetting() const { return this->kind == OpenTTDSettingKind::Bool; }

	int32_t Read(const void *object) const { return openttd_rust_setting_read(*this, object); }
};

/** String settings. */
struct StringSettingDesc : SettingDesc {};

/**
 * Get the setting description of this setting as an integer setting.
 * @return The integer setting description.
 */
inline const IntSettingDesc *SettingDesc::AsIntSetting() const
{
	assert(this->IsIntSetting());
	return static_cast<const IntSettingDesc *>(this);
}

/**
 * Get the setting description of this setting as a string setting.
 * @return The string setting description.
 */
inline const StringSettingDesc *SettingDesc::AsStringSetting() const
{
	assert(this->IsStringSetting());
	return static_cast<const StringSettingDesc *>(this);
}

/** Given a name of any setting, return any setting description of it, or \c nullptr. */
inline const SettingDesc *GetSettingFromName(std::string_view name) { return static_cast<const SettingDesc *>(openttd_rust_setting_from_name(RustByteSpan(name))); }
inline bool SetSettingValue(const IntSettingDesc *sd, int32_t value, bool force_newgame = false) { return openttd_rust_set_int_setting(*sd, value, force_newgame) != 0; }
inline bool SetSettingValue(const StringSettingDesc *sd, std::string_view value, bool force_newgame = false) { return openttd_rust_set_string_setting(*sd, RustByteSpan(value), force_newgame) != 0; }

/** Get the settings with SettingFlag::Sandbox. */
std::vector<const SettingDesc *> GetSandboxSettings();

#endif /* SETTINGS_INTERNAL_H */
