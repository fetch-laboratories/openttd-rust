/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file game_config.hpp GameConfig stores the configuration settings of every Game. */

#ifndef GAME_CONFIG_HPP
#define GAME_CONFIG_HPP

#include "../script/script_config.hpp"
#include "game_info.hpp"

/** The configuration of the Game Script: a view of a Rust record, as #ScriptConfig. */
class GameConfig : public ScriptConfig {
public:
	/**
	 * Get the config of a company.
	 */
	static GameConfig *GetConfig(ScriptSettingSource source = SSS_DEFAULT) { return ScriptConfigView<GameConfig>(openttd_rust_game_config_get(source)); }

	class GameInfo *GetInfo() const { return static_cast<class GameInfo *>(ScriptConfig::GetInfo()); }

	/**
	 * When ever the Game Scanner is reloaded, all infos become invalid. This
	 *  function tells GameConfig about this.
	 * @param force_exact_match If true try to find the exact same version
	 *   as specified. If false any version is ok.
	 * @return \c true if the reset was successful, \c false if the Game was no longer
	 *  found.
	 */
	bool ResetInfo(bool force_exact_match) { return openttd_rust_script_config_reset_info(this, force_exact_match) != 0; }
};

static_assert(std::is_trivially_copyable_v<GameConfig> && std::is_trivially_destructible_v<GameConfig>);
static_assert(sizeof(GameConfig) == sizeof(OpenTTDScriptConfig) && alignof(GameConfig) == alignof(OpenTTDScriptConfig));

#endif /* GAME_CONFIG_HPP */
