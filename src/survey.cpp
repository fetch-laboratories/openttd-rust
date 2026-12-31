/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file survey.cpp Functions to survey the current game / system, for crashlog and network-survey. */

#include "stdafx.h"

#include "survey.h"

#include "network/network.h"
#include "settings_type.h"
#include "3rdparty/fmt/ranges.h"

#include "currency.h"
#include "language.h"

#include "music/music_driver.hpp"
#include "video/video_driver.hpp"

#include "base_media_base.h"
#include "base_media_graphics.h"
#include "base_media_music.h"
#include "base_media_sounds.h"
#include "blitter/factory.hpp"

#include "rust/clock_ffi.h"
#include "rust/survey_ffi.h"

#include "safeguards.h"

/** Convert settings to JSON; skip_if_default leaves out any settings that are on their default value. */
void SurveySettings(JsonRef survey, bool skip_if_default) { openttd_rust_survey_settings(survey.Get(), skip_if_default); }

/**
 * Convert compiler information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyCompiler(JsonRef survey)
{
	openttd_rust_survey_compiler(survey.Get());
}

/**
 * Convert generic OpenTTD information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyOpenTTD(JsonRef survey)
{
	openttd_rust_survey_openttd(survey.Get(), &GetRustSharedServices());
}

/**
 * Convert game session information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyGameSession(JsonRef survey)
{
	openttd_rust_survey_game_session(survey.Get());
}

/**
 * Convert generic game information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyConfiguration(JsonRef survey)
{
	survey["network"] = _networking ? (_network_server ? "server" : "client") : "no";
	if (_current_language != nullptr) {
		survey["language"]["filename"] = FS2OTTD(GetLanguageFile(*_current_language).filename().native());
		survey["language"]["name"] = _current_language->header.name;
		survey["language"]["isocode"] = _current_language->header.isocode;
	}
	if (BlitterFactory::GetCurrentBlitter() != nullptr) {
		survey["blitter"] = BlitterFactory::GetCurrentBlitter()->GetName();
	}
	if (MusicDriver::GetInstance() != nullptr) {
		survey["music_driver"] = MusicDriver::GetInstance()->GetName();
	}
	if (auto name = GetActiveSoundDriverName(); name.has_value()) {
		survey["sound_driver"] = *name;
	}
	if (VideoDriver::GetInstance() != nullptr) {
		survey["video_driver"] = VideoDriver::GetInstance()->GetName();
		survey["video_info"] = VideoDriver::GetInstance()->GetInfoString();
	}
	if (BaseGraphics::GetUsedSet() != nullptr) {
		survey["graphics_set"] = fmt::format("{}.{}", BaseGraphics::GetUsedSet()->Name(), fmt::join(BaseGraphics::GetUsedSet()->Version(), "."));
		const GRFConfig *extra_cfg = BaseGraphics::GetUsedSet()->GetExtraConfig();
		if (extra_cfg != nullptr && !extra_cfg->param.empty()) {
			survey["graphics_set_parameters"] = std::span<const uint32_t>(extra_cfg->param);
		} else {
			survey["graphics_set_parameters"] = std::span<const uint32_t>();
		}
	}
	if (BaseMusic::GetUsedSet() != nullptr) {
		survey["music_set"] = fmt::format("{}.{}", BaseMusic::GetUsedSet()->Name(), fmt::join(BaseMusic::GetUsedSet()->Version(), "."));
	}
	if (BaseSounds::GetUsedSet() != nullptr) {
		survey["sound_set"] = fmt::format("{}.{}", BaseSounds::GetUsedSet()->Name(), fmt::join(BaseSounds::GetUsedSet()->Version(), "."));
	}
}

/**
 * Convert font information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyFont(JsonRef survey)
{
	openttd_rust_survey_font(survey.Get());
}

/**
 * Convert company information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyCompanies(JsonRef survey)
{
	openttd_rust_survey_companies(survey.Get(), &GetRustClockServices());
}

/**
 * Convert timer information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyTimers(JsonRef survey)
{
	openttd_rust_survey_timers(survey.Get());
}

/**
 * Convert GRF information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyGrfs(JsonRef survey)
{
	openttd_rust_survey_grfs(survey.Get());
}

/**
 * Convert game-script information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyGameScript(JsonRef survey)
{
	openttd_rust_survey_game_script(survey.Get());
}

/**
 * Convert compiled libraries information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyLibraries(JsonRef survey)
{
	openttd_rust_survey_libraries(survey.Get());
}

/**
 * Convert plugin information to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyPlugins(JsonRef survey)
{
	openttd_rust_survey_plugins(survey.Get());
}

/**
 * Convert information of the operating system to JSON.
 *
 * @param survey The JSON object.
 */
void SurveyOS(JsonRef survey)
{
	openttd_rust_survey_os(survey.Get());
}
