/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file survey_ffi.h The parts of the survey whose state Rust owns (survey.rs), for survey.cpp. */
#ifndef RUST_SURVEY_FFI_H
#define RUST_SURVEY_FFI_H
#include "call_ffi.h"
#include <stdint.h>
struct OpenTTDClockServices;
struct OpenTTDSharedServices;
struct OpenTTDRustJson;

/* Each entry fills a live null value, or assigns to it. */
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_survey_companies(OpenTTDRustJson *survey, const OpenTTDClockServices *services);
void OPENTTD_RUST_CALL openttd_rust_survey_compiler(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_configuration(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_font(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_game_script(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_game_session(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_grfs(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_libraries(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_openttd(OpenTTDRustJson *survey, const OpenTTDSharedServices *shared);
void OPENTTD_RUST_CALL openttd_rust_survey_os(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_plugins(OpenTTDRustJson *survey);
void OPENTTD_RUST_CALL openttd_rust_survey_settings(OpenTTDRustJson *survey, uint8_t skip_if_default);
void OPENTTD_RUST_CALL openttd_rust_survey_timers(OpenTTDRustJson *survey);
}
#endif /* RUST_SURVEY_FFI_H */
