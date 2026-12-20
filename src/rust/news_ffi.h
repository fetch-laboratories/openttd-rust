/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file news_ffi.h Native news, string, error message, console, network chat and text message and script event entries that Rust calls, bound once for the process. */
#ifndef RUST_NEWS_FFI_H
#define RUST_NEWS_FFI_H
#include <cstddef>
#include <cstdint>
#include "abi-record-news.h"
#include "abi-record-script_event.h"
#include "byte_span_ffi.h"
#include "encoded_ffi.h"
#include "service_defaults.hpp"

struct Company;
class ScriptEvent;

/** Storage for one StringParameter, constructed in place on the Rust caller's stack. */
struct OpenTTDStringParameterSlot {
	alignas(8) uint8_t bytes[64];
};
/** Receives the bytes of a native string during the call that produced it. */
using OpenTTDRustStringSink = void (*)(void *target, const uint8_t *bytes, size_t length) noexcept;

struct OpenTTDNewsServices {
	void (*add_news_item)(const OpenTTDAddNewsItemArgs *args) noexcept OPENTTD_SERVICE_DEFAULT(add_news_item);
	void (*assert_encoded)(uint32_t codepoint, size_t length) noexcept OPENTTD_SERVICE_DEFAULT(assert_encoded);
	void (*company_news_company_name)(const NewsAllocatedData *data, OpenTTDRustStringSink sink, void *target) noexcept OPENTTD_SERVICE_DEFAULT(company_news_company_name);
	NewsAllocatedData *(*company_news_information)(uint32_t title, const Company *c, const Company *other) noexcept OPENTTD_SERVICE_DEFAULT(company_news_information);
	void (*company_news_other_company_name)(const NewsAllocatedData *data, OpenTTDRustStringSink sink, void *target) noexcept OPENTTD_SERVICE_DEFAULT(company_news_other_company_name);
	void (*delete_industry_news)(uint16_t industry) noexcept OPENTTD_SERVICE_DEFAULT(delete_industry_news);
	void (*delete_station_news)(uint16_t station) noexcept OPENTTD_SERVICE_DEFAULT(delete_station_news);
	void (*delete_vehicle_news)(uint32_t vehicle, uint8_t advice_type) noexcept OPENTTD_SERVICE_DEFAULT(delete_vehicle_news);
	void (*get_string)(uint32_t string, const OpenTTDRustEncodedParameter *args, OpenTTDStringParameterSlot *slots, size_t count, OpenTTDRustStringSink sink, void *target) noexcept OPENTTD_SERVICE_DEFAULT(get_string);
	void (*iconsole_print)(uint16_t colour_code, OpenTTDByteSpan string) noexcept OPENTTD_SERVICE_DEFAULT(iconsole_print);
	void (*network_server_send_chat)(uint8_t action, uint8_t type, int32_t dest, OpenTTDByteSpan msg, uint32_t from_id, int64_t data, bool from_admin) noexcept OPENTTD_SERVICE_DEFAULT(network_server_send_chat);
	void (*network_text_message)(uint8_t action, uint16_t colour, bool self_send, OpenTTDByteSpan name, OpenTTDByteSpan str, const OpenTTDRustEncodedParameter *data) noexcept OPENTTD_SERVICE_DEFAULT(network_text_message);
	void (*show_error_message)(OpenTTDByteSpan summary_msg, OpenTTDByteSpan detailed_msg, uint8_t wl, int32_t x, int32_t y, OpenTTDByteSpan extra_msg, uint8_t company) noexcept OPENTTD_SERVICE_DEFAULT(show_error_message);
	uint8_t string_assertions;
};
extern "C" void openttd_rust_news_bind(const OpenTTDNewsServices *services);

struct OpenTTDScriptEventServices {
	void (*add_ref)(ScriptEvent *event) noexcept OPENTTD_SERVICE_DEFAULT(add_ref);
	ScriptEvent *(*create_event)(const OpenTTDScriptEvent *event) noexcept OPENTTD_SERVICE_DEFAULT(create_event);
	void (*release_event)(ScriptEvent *event) noexcept OPENTTD_SERVICE_DEFAULT(release_event);
};
extern "C" void openttd_rust_script_event_bind(const OpenTTDScriptEventServices *services);
/** The production table, which `process_services.cpp` binds at startup. */
const OpenTTDScriptEventServices &GetRustScriptEventServices() noexcept;
#endif /* RUST_NEWS_FFI_H */
