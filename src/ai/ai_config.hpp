/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ai_config.hpp AIConfig stores the configuration settings of every AI. */

#ifndef AI_CONFIG_HPP
#define AI_CONFIG_HPP

#include "../script/script_config.hpp"
#include "../company_type.h"
#include "ai_info.hpp"

/** The configuration of an AI: a view of a Rust record, as #ScriptConfig. */
class AIConfig : public ScriptConfig {
public:
	/**
	 * Get the config of a company.
	 */
	static AIConfig *GetConfig(CompanyID company, ScriptSettingSource source = SSS_DEFAULT) { return ScriptConfigView<AIConfig>(openttd_rust_ai_config_get(company.base(), source)); }

	class AIInfo *GetInfo() const { return static_cast<class AIInfo *>(ScriptConfig::GetInfo()); }

	/**
	 * When ever the AI Scanner is reloaded, all infos become invalid. This
	 *  function tells AIConfig about this.
	 * @param force_exact_match If true try to find the exact same version
	 *   as specified. If false any version is ok.
	 * @return \c true if the reset was successful, \c false if the AI was no longer
	 *  found.
	 */
	bool ResetInfo(bool force_exact_match) { return openttd_rust_script_config_reset_info(this, force_exact_match) != 0; }
};

static_assert(std::is_trivially_copyable_v<AIConfig> && std::is_trivially_destructible_v<AIConfig>);
static_assert(sizeof(AIConfig) == sizeof(OpenTTDScriptConfig) && alignof(AIConfig) == alignof(OpenTTDScriptConfig));

#endif /* AI_CONFIG_HPP */
