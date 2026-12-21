/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_goal_ffi.h Rust-owned `ScriptGoal` bodies; see `script_goal.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_GOAL_FFI_H
#define OPENTTD_RUST_SCRIPT_GOAL_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_is_valid_goal(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_is_valid_goal_destination(const OpenTTDScriptHostServices *, int32_t, uint8_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_new(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, const OpenTTDScriptTextInput *, uint8_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_remove(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_set_destination(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint8_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_set_text(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_set_progress(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_set_completed(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, bool);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_is_completed(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_do_question(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int64_t, uint32_t, bool, const OpenTTDScriptTextInput *, uint32_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_question(const OpenTTDScriptHostServices *, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_question_client(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_goal_close_question(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int64_t);
}
#endif /* OPENTTD_RUST_SCRIPT_GOAL_FFI_H */
