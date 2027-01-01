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
#include "fileio_type.h"

#include "rust/services_ffi.h"
#include "rust/string_services.h"

#include "abi-table-crash_log.h"
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDCrashLogServices.hpp"

#include "safeguards.h"

extern "C" {
void openttd_rust_crash_log_init_thread();
void openttd_rust_crash_log_bind(const OpenTTDCrashLogServices *services);
void openttd_rust_set_current_thread_name(OpenTTDByteSpan name);
}

/** The value that Rust gives a survey slot to fill. */
static JsonRef SurveyValue(void *survey)
{
	return JsonRef{static_cast<OpenTTDRustJson *>(survey)};
}

static const OpenTTDCrashLogServices _rust_crash_log_services{
	.shared = &GetRustSharedServices(),
	.survey_configuration = [](void *survey) noexcept { SurveyConfiguration(SurveyValue(survey)); },
	.transmit_survey = []() noexcept { _survey.Transmit(NetworkSurveyHandler::Reason::CRASH, true); },
};
[[maybe_unused]] static const bool _rust_crash_log_bound = (openttd_rust_crash_log_bind(&_rust_crash_log_services), true);
bool CheckAbi_crash_log() { return AbiServicesComplete(_rust_crash_log_services); }

/* static */ void CrashLog::InitThread() { openttd_rust_crash_log_init_thread(); }

void SetCurrentThreadName(const std::string &name) { openttd_rust_set_current_thread_name(RustByteSpan(name)); }
