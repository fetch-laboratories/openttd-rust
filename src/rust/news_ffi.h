/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file news_ffi.h The records of news items, string parameters and script events, and the script event entries that Rust calls, bound once for the process. */
#ifndef RUST_NEWS_FFI_H
#define RUST_NEWS_FFI_H
#include <cstddef>
#include <cstdint>
#include "abi-record-news.h"
#include "abi-record-script_event.h"
#include "byte_span_ffi.h"
#include "encoded_ffi.h"
#include "service_defaults.hpp"
#include "string_sink_ffi.h"

struct Company;
class ScriptEvent;

/** Storage for one StringParameter, constructed in place on the Rust caller's stack. */
struct OpenTTDStringParameterSlot {
	alignas(8) uint8_t bytes[64];
};

struct OpenTTDScriptEventServices {
	void (*add_ref)(ScriptEvent *event) noexcept OPENTTD_SERVICE_DEFAULT(add_ref);
	ScriptEvent *(*create_event)(const OpenTTDScriptEvent *event) noexcept OPENTTD_SERVICE_DEFAULT(create_event);
	void (*release_event)(ScriptEvent *event) noexcept OPENTTD_SERVICE_DEFAULT(release_event);
};
extern "C" void openttd_rust_script_event_bind(const OpenTTDScriptEventServices *services);
/** The production table, which `services_process.cpp` binds at startup. */
const OpenTTDScriptEventServices &GetRustScriptEventServices() noexcept;
#endif /* RUST_NEWS_FFI_H */
