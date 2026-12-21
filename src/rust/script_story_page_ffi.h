/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_story_page_ffi.h Rust-owned `ScriptStoryPage` button bodies; see `script_story_page.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_STORY_PAGE_FFI_H
#define OPENTTD_RUST_SCRIPT_STORY_PAGE_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_is_valid_story_page(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_is_valid_story_page_element(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_is_valid_story_page_element_type(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_new(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_new_element(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, uint8_t, int64_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_update_element(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t, const OpenTTDScriptTextInput *);
int64_t OPENTTD_RUST_CALL openttd_rust_script_story_page_get_page_sort_value(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_story_page_get_page_element_sort_value(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_set_title(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
int32_t OPENTTD_RUST_CALL openttd_rust_script_story_page_get_company(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_story_page_get_date(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_set_date(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_show(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_remove(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_remove_element(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_story_page_list(const OpenTTDScriptHostServices *, OpenTTDScriptList *, int32_t);
void OPENTTD_RUST_CALL openttd_rust_script_story_page_element_list(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_story_page_is_valid_story_page_button_flags(uint8_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_story_page_make_push_button_reference(uint8_t, uint8_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_story_page_make_tile_button_reference(uint8_t, uint8_t, uint8_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_story_page_make_vehicle_button_reference(uint8_t, uint8_t, uint8_t, uint32_t);
}
#endif /* OPENTTD_RUST_SCRIPT_STORY_PAGE_FFI_H */
