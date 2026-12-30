/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file crashlog.cpp The C++ that the crash log of Rust (crashlog.rs) still calls, and the entries of its C++ callers. */

#include "stdafx.h"
#include "crashlog.h"
#include "survey.h"
#include "thread.h"
#include "video/video_driver.hpp"
#include "network/network_survey.h"
#include "news_func.h"
#include "news_gui.h"
#include "fileio_type.h"
#include "timer/timer_game_calendar.h"

#include "core/format.hpp"

#include "rust/services_ffi.h"
#include "rust/string_services.h"

#include "abi-table-crash_log.h"
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDCrashLogServices.hpp"

#include "safeguards.h"

extern "C" {
void openttd_rust_crash_log_init_thread();
void openttd_rust_crash_log_initialise(const OpenTTDCrashLogServices *services);
void openttd_rust_set_current_thread_name(OpenTTDByteSpan name);
}

/**
 * Writes up to 32 recent news messages to the buffer, with the most recent first.
 * @param output_iterator Iterator to write the output to.
 */
static void SurveyRecentNews(JsonRef json)
{
	json.SetArray();

	int i = 0;
	for (const auto &news : GetNews()) {
		TimerGameCalendar::YearMonthDay ymd = TimerGameCalendar::ConvertDateToYMD(news.date);
		json.Append() = fmt::format("({}-{:02}-{:02}) String: {}, Type: {}, Ref1: {}, {}, Ref2: {}, {}",
		               ymd.year, ymd.month + 1, ymd.day, news.GetStatusText(), news.type,
		               news.ref1.index(), SerialiseNewsReference(news.ref1),
		               news.ref2.index(), SerialiseNewsReference(news.ref2));
		if (++i > 32) break;
	}
}

/** The value that Rust gives a survey slot to fill. */
static JsonRef SurveyValue(void *survey)
{
	return JsonRef{static_cast<OpenTTDRustJson *>(survey)};
}

static const OpenTTDCrashLogServices _rust_crash_log_services{
	.shared = &GetRustSharedServices(),
	.survey_compiler = [](void *survey) noexcept { SurveyCompiler(SurveyValue(survey)); },
	.survey_configuration = [](void *survey) noexcept { SurveyConfiguration(SurveyValue(survey)); },
	.survey_libraries = [](void *survey) noexcept { SurveyLibraries(SurveyValue(survey)); },
	.survey_recent_news = [](void *survey) noexcept { SurveyRecentNews(SurveyValue(survey)); },
	.transmit_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::CRASH, true); },
};
bool CheckAbi_crash_log() { return AbiServicesComplete(_rust_crash_log_services); }

/* static */ void CrashLog::InitialiseCrashLog() { openttd_rust_crash_log_initialise(&_rust_crash_log_services); }
/* static */ void CrashLog::InitThread() { openttd_rust_crash_log_init_thread(); }

void SetCurrentThreadName(const std::string &name) { openttd_rust_set_current_thread_name(RustByteSpan(name)); }
