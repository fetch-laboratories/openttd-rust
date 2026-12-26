/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file settings_func.h Functions related to setting/changing the settings. */

#ifndef SETTINGS_FUNC_H
#define SETTINGS_FUNC_H

#include "company_type.h"
#include "string_type.h"
#include "newgrf_config.h"
#include "rust/settings_ffi.h"

/* Rust owns the settings and their files (settings.rs, settings/config.rs). */

/** Set a setting with the text of its value. */
inline void IConsoleSetSetting(std::string_view name, std::string_view value, bool force_newgame = false) { openttd_rust_iconsole_set_setting(RustByteSpan(name), RustByteSpan(value), force_newgame); }
/** Set an integer setting with its value. */
inline void IConsoleSetSetting(std::string_view name, int32_t value)
{
	const OpenTTDSettingDesc *sd = openttd_rust_setting_from_name(RustByteSpan(name));
	assert(sd != nullptr);
	openttd_rust_set_int_setting(*sd, value, false);
}
/** Output value of a specific setting to the console. */
inline void IConsoleGetSetting(std::string_view name, bool force_newgame = false) { openttd_rust_iconsole_get_setting(RustByteSpan(name), force_newgame); }
/** List all settings, or those whose name contains the prefilter, and their value to the console. */
inline void IConsoleListSettings(std::string_view prefilter) { openttd_rust_iconsole_list_settings(RustByteSpan(prefilter)); }

/** Load the values from the configuration files, or for \a startup those that the drivers need. */
inline void LoadFromConfig(bool startup = false) { openttd_rust_load_from_config(startup); }
/** Save the values to the configuration files. */
inline void SaveToConfig() { openttd_rust_save_to_config(); }

/** Get the list of known NewGrf presets. */
inline StringList GetGRFPresetList()
{
	StringList list;
	openttd_rust_get_grf_preset_list(&list, [](void *target, OpenTTDByteSpan name) noexcept { static_cast<StringList *>(target)->emplace_back(RustByteSpanView(name)); });
	return list;
}
/** Load a NewGRF configuration by preset-name. */
inline OwnedGRFConfigList LoadGRFPresetFromConfig(std::string_view config_name)
{
	OwnedGRFConfigList config;
	openttd_rust_load_grf_preset_from_config(RustByteSpan(config_name), &config);
	return config;
}
/** Save a NewGRF configuration with a preset name. */
inline void SaveGRFPresetToConfig(std::string_view config_name, GRFConfigList &config) { openttd_rust_save_grf_preset_to_config(RustByteSpan(config_name), &config); }
/** Delete a NewGRF configuration by preset name. */
inline void DeleteGRFPresetFromConfig(std::string_view config_name) { openttd_rust_delete_grf_preset_from_config(RustByteSpan(config_name)); }

#endif /* SETTINGS_FUNC_H */
