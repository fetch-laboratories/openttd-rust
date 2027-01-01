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
#include "rust/settings_ffi.h"

/* Rust owns the settings and their files (settings.rs, settings/config.rs). */

/** Set an integer setting with its value. */
inline void IConsoleSetSetting(std::string_view name, int32_t value)
{
	const OpenTTDSettingDesc *sd = openttd_rust_setting_from_name(RustByteSpan(name));
	assert(sd != nullptr);
	openttd_rust_set_int_setting(*sd, value, false);
}

/** Save the values to the configuration files. */
inline void SaveToConfig() { openttd_rust_save_to_config(); }

#endif /* SETTINGS_FUNC_H */
