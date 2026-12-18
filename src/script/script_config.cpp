/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_config.cpp Implementation of ScriptConfig. */

#include "../stdafx.h"
#include "script_info.hpp"
#include "../rust/services_ffi.h"
#include "../textfile_gui.h"
#include "../string_func.h"

#include "table/strings.h"

#include "../safeguards.h"

void ScriptConfig::ResetEditableSettings(bool yet_to_start)
{
	openttd_rust_script_config_reset_editable_settings(this, GetRustSharedServices(), yet_to_start);
}

std::optional<std::string> ScriptConfig::GetTextfile(TextfileType type, CompanyID slot) const
{
	if (slot == CompanyID::Invalid() || this->GetInfo() == nullptr) return std::nullopt;

	return ::GetTextfile(type, (slot == OWNER_DEITY) ? GAME_DIR : AI_DIR, this->GetInfo()->GetMainScript());
}

/**
 * Free the data a configuration held for its script: the `delete` of its `std::unique_ptr`.
 * @param data The data.
 */
static void OPENTTD_RUST_CALL DeleteScriptData(OpenTTDScriptData *data) noexcept
{
	delete reinterpret_cast<ScriptInstance::ScriptData *>(data);
}

void ScriptConfig::SetToLoadData(ScriptInstance::ScriptData *data)
{
	openttd_rust_script_config_set_to_load_data(this, reinterpret_cast<OpenTTDScriptData *>(data), DeleteScriptData);
}

/**
 * Find the label of a value of a setting: `labels.find(value)` of the original's map.
 * @param config_item The setting.
 * @param value The value.
 * @return The label, or \c nullptr when the value has none.
 */
const OpenTTDScriptConfigLabel *FindLabel(const ScriptConfigItem &config_item, int value)
{
	auto it = std::ranges::lower_bound(config_item.labels, value, std::less{}, &OpenTTDScriptConfigLabel::value);
	return it != std::end(config_item.labels) && it->value == value ? it : nullptr;
}

static std::pair<StringParameter, StringParameter> GetValueParams(const ScriptConfigItem &config_item, int value)
{
	if (ScriptConfigFlags{config_item.flags}.Test(ScriptConfigFlag::Boolean)) return {value != 0 ? STR_CONFIG_SETTING_ON : STR_CONFIG_SETTING_OFF, {}};

	const OpenTTDScriptConfigLabel *label = FindLabel(config_item, value);
	if (label != nullptr) return {STR_JUST_RAW_STRING, std::string{RustBytesView(label->text)}};

	return {STR_JUST_INT, value};
}

/**
 * Get string to display this setting in the configuration interface.
 * @param config_item The setting.
 * @param value Current value.
 * @returns String to display.
 */
std::string GetString(const ScriptConfigItem &config_item, int value)
{
	auto [param1, param2] = GetValueParams(config_item, value);
	std::string_view description = RustBytesView(config_item.description);
	return description.empty()
		? ::GetString(STR_JUST_STRING1, param1, param2)
		: ::GetString(STR_AI_SETTINGS_SETTING, description, param1, param2);
}

/**
 * Get text colour to display this setting in the configuration interface.
 * @param config_item The setting.
 * @returns Text colour to display this setting.
 */
TextColour GetColour(const ScriptConfigItem &config_item)
{
	return RustBytesView(config_item.description).empty() ? TC_ORANGE : TC_LIGHT_BLUE;
}

