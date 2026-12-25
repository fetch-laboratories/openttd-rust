/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file admin_conversion_ffi.h The conversions between Squirrel values and JSON (admin_conversion.rs). */
#ifndef RUST_ADMIN_CONVERSION_FFI_H
#define RUST_ADMIN_CONVERSION_FFI_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "abi-record-admin_conversion.h"

/** One conversion. */
struct OpenTTDRustAdminConversion;

/** The calls that a conversion asks for. */
enum OpenTTDRustAdminOperation : uint8_t {
	OTTD_ADMIN_DONE, ///< No call: the conversion is over. To JSON, value is whether it succeeded.
	OTTD_ADMIN_GET_TYPE, ///< sq_gettype(vm, value).
	OTTD_ADMIN_GET_BOOL, ///< sq_getbool(vm, value).
	OTTD_ADMIN_GET_INTEGER, ///< sq_getinteger(vm, value).
	OTTD_ADMIN_GET_STRING, ///< sq_getstring(vm, value).
	OTTD_ADMIN_KEY_TO_STRING, ///< sq_tostring(vm, -2), then sq_getstring(vm, -1).
	OTTD_ADMIN_NEXT, ///< sq_next(vm, value), which answers 1 while there is a pair.
	OTTD_ADMIN_POP, ///< sq_pop(vm, value).
	OTTD_ADMIN_GET_TOP, ///< sq_gettop(vm).
	OTTD_ADMIN_SET_TOP, ///< sq_settop(vm, value).
	OTTD_ADMIN_PUSH_NULL, ///< sq_pushnull(vm).
	OTTD_ADMIN_PUSH_BOOL, ///< sq_pushbool(vm, value).
	OTTD_ADMIN_PUSH_INTEGER, ///< sq_pushinteger(vm, value).
	OTTD_ADMIN_PUSH_STRING, ///< sq_pushstring(vm, bytes).
	OTTD_ADMIN_NEW_TABLE, ///< sq_newtable(vm).
	OTTD_ADMIN_NEW_ARRAY, ///< sq_newarray(vm, 0).
	OTTD_ADMIN_RAW_SET, ///< sq_rawset(vm, -3).
	OTTD_ADMIN_ARRAY_APPEND, ///< sq_arrayappend(vm, -2).
	OTTD_ADMIN_LOG_ERROR, ///< ScriptLog::Error(bytes).
};

/* The Rust module states the contract of the handles. C++ runs each call after advance returns, so
 * an exception of the VM or the log crosses no Rust frame; destroying the engine then makes no
 * further call. */
extern "C" {
OpenTTDRustAdminConversion *OPENTTD_RUST_CALL openttd_rust_admin_conversion_make_json(int64_t index, int32_t depth);
OpenTTDRustAdminConversion *OPENTTD_RUST_CALL openttd_rust_admin_conversion_get_object(OpenTTDByteSpan text);
OpenTTDRustAdminAction OPENTTD_RUST_CALL openttd_rust_admin_conversion_advance(OpenTTDRustAdminConversion *engine, uint64_t response, OpenTTDByteSpan bytes);
uint8_t OPENTTD_RUST_CALL openttd_rust_admin_conversion_dump(const OpenTTDRustAdminConversion *engine, void (OPENTTD_RUST_CALL *sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
void OPENTTD_RUST_CALL openttd_rust_admin_conversion_destroy(OpenTTDRustAdminConversion *engine);
}
#endif /* RUST_ADMIN_CONVERSION_FFI_H */
