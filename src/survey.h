/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file survey.h Functions to survey the current game / system, for crashlog and network-survey. */

#ifndef SURVEY_H
#define SURVEY_H

#include "rust/json.hpp"

void SurveyMemoryToText(JsonRef survey, uint64_t memory);

void SurveyCompanies(JsonRef survey);
void SurveyCompiler(JsonRef survey);
void SurveyGameSession(JsonRef survey);
void SurveyConfiguration(JsonRef survey);
void SurveyFont(JsonRef survey);
void SurveyGameScript(JsonRef survey);
void SurveyGamelog(JsonRef survey);
void SurveyGrfs(JsonRef survey);
void SurveyLibraries(JsonRef survey);
void SurveyPlugins(JsonRef survey);
void SurveyOpenTTD(JsonRef survey);
void SurveySettings(JsonRef survey, bool skip_if_default);
void SurveyTimers(JsonRef survey);

/* Defined in os/<os>/survey_<os>.cpp. */
void SurveyOS(JsonRef json);

#endif /* SURVEY_H */
