/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_news_ffi.h Rust-owned `ScriptNews` bodies; see `script_news.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_NEWS_FFI_H
#define OPENTTD_RUST_SCRIPT_NEWS_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_news_create(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, const OpenTTDScriptTextInput *, uint32_t, int32_t, uint32_t, int64_t);
}
#endif /* OPENTTD_RUST_SCRIPT_NEWS_FFI_H */
