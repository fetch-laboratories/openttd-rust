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
#include "music/music_driver.hpp"
#include "sound/sound_driver.hpp"
#include "video/video_driver.hpp"
#include "saveload/saveload.h"
#include "screenshot.h"
#include "network/network_survey.h"
#include "news_func.h"
#include "news_gui.h"
#include "fileio_type.h"
#include "gfx_func.h"
#include "timer/timer_game_calendar.h"

#include "3rdparty/fmt/chrono.h"
#include "3rdparty/fmt/std.h"
#include "core/format.hpp"

#include "rust/owned_bytes.h"
#include "rust/services_ffi.h"
#include "rust/string_services.h"

#include "abi-table-crash_log.h"
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDCrashLogServices.hpp"

#ifdef WITH_UNOFFICIAL_BREAKPAD
#	ifdef _WIN32
#		include <client/windows/handler/exception_handler.h>
#	else
#		include <client/linux/handler/exception_handler.h>
#	endif
#	include "fileio_func.h"
#endif

#include "safeguards.h"

extern "C" {
void openttd_rust_crash_log_init_thread();
void openttd_rust_crash_log_initialise(const OpenTTDCrashLogServices *services);
void openttd_rust_crash_log_set_error_message(OpenTTDByteSpan message);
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

#ifdef WITH_UNOFFICIAL_BREAKPAD
/** Give the dump that Breakpad wrote its final name, which is the context. */
#	ifdef _WIN32
static bool MinidumpCallback(const wchar_t *dump_dir, const wchar_t *minidump_id, void *context, EXCEPTION_POINTERS *, MDRawAssertionInfo *, bool succeeded)
{
	std::rename(fmt::format("{}/{}.dmp", FS2OTTD(dump_dir), FS2OTTD(minidump_id)).c_str(), static_cast<const std::string *>(context)->c_str());
	return succeeded;
}
#	else
static bool MinidumpCallback(const google_breakpad::MinidumpDescriptor &descriptor, void *context, bool succeeded)
{
	std::rename(descriptor.path(), static_cast<const std::string *>(context)->c_str());
	return succeeded;
}
#	endif

/** Write the dump of the crash under its final name. */
static uint8_t WriteCrashDump(OpenTTDByteSpan filename) noexcept
{
	std::string name{RustByteSpanView(filename)};
#	ifdef _WIN32
	return google_breakpad::ExceptionHandler::WriteMinidump(OTTD2FS(RustBytesView(_personal_dir)), MinidumpCallback, &name);
#	else
	return google_breakpad::ExceptionHandler::WriteMinidump(std::string{RustBytesView(_personal_dir)}, MinidumpCallback, &name);
#	endif
}
#endif /* WITH_UNOFFICIAL_BREAKPAD */

static const OpenTTDCrashLogServices _rust_crash_log_services{
	.has_gui = []() noexcept -> uint8_t { return VideoDriver::GetInstance() == nullptr || VideoDriver::GetInstance()->HasGUI(); },
	.make_screenshot = [](OpenTTDByteSpan name, void *path) noexcept -> uint8_t {
		/* Don't draw when we have invalid screen size */
		if (_screen.width < 1 || _screen.height < 1 || _screen.dst_ptr == nullptr) return 0;

		if (!MakeScreenshot(SC_CRASHLOG, std::string{RustByteSpanView(name)})) return 0;
		RustBytesAssign(*static_cast<RustVector<uint8_t> *>(path), _full_screenshot_path);
		return 1;
	},
	.save_game = [](OpenTTDByteSpan filename) noexcept -> uint8_t {
		try {
			/* Don't do a threaded saveload. */
			return SaveOrLoad(RustByteSpanView(filename), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK;
		} catch (...) {
			return 0;
		}
	},
	.shared = &GetRustSharedServices(),
	.stop_drivers = []() noexcept {
		if (MusicDriver::GetInstance() != nullptr) MusicDriver::GetInstance()->Stop();
		if (SoundDriver::GetInstance() != nullptr) SoundDriver::GetInstance()->Stop();
		if (VideoDriver::GetInstance() != nullptr) VideoDriver::GetInstance()->Stop();
	},
	.survey_compiler = [](void *survey) noexcept { SurveyCompiler(SurveyValue(survey)); },
	.survey_configuration = [](void *survey) noexcept { SurveyConfiguration(SurveyValue(survey)); },
	.survey_libraries = [](void *survey) noexcept { SurveyLibraries(SurveyValue(survey)); },
	.survey_openttd = [](void *survey) noexcept { SurveyOpenTTD(SurveyValue(survey)); },
	.survey_recent_news = [](void *survey) noexcept { SurveyRecentNews(SurveyValue(survey)); },
	.survey_session = [](void *survey) noexcept { SurveyGameSession(SurveyValue(survey)); },
	.transmit_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::CRASH, true); },
#ifdef WITH_UNOFFICIAL_BREAKPAD
	.write_crash_dump = WriteCrashDump,
#else
	.write_crash_dump = nullptr,
#endif
};
bool CheckAbi_crash_log() { return AbiServicesComplete(_rust_crash_log_services); }

/* static */ void CrashLog::InitialiseCrashLog() { openttd_rust_crash_log_initialise(&_rust_crash_log_services); }
/* static */ void CrashLog::InitThread() { openttd_rust_crash_log_init_thread(); }
/* static */ void CrashLog::SetErrorMessage(const std::string &message) { openttd_rust_crash_log_set_error_message(RustByteSpan(message)); }

void SetCurrentThreadName(const std::string &name) { openttd_rust_set_current_thread_name(RustByteSpan(name)); }
