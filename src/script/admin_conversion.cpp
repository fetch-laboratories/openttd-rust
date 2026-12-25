/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file admin_conversion.cpp The calls of the VM and the script log that the conversions of admin_conversion.rs ask for. */
#include "../stdafx.h"
#include "admin_conversion.hpp"

#include "../rust/admin_conversion_ffi.h"
#include "../rust/json.hpp"
#include "api/script_log.hpp"
#include "script_instance.hpp"

#include "../safeguards.h"

static_assert(sizeof(SQInteger) == 8 && std::is_signed_v<SQInteger>);
static_assert(sizeof(int) == 4 && SQUIRREL_MAX_DEPTH == 25);
static_assert(OT_NULL == 0x01000001 && OT_BOOL == 0x01000008 && OT_STRING == 0x08000010);
static_assert(OT_INTEGER == 0x05000002 && OT_TABLE == 0x0A000020 && OT_ARRAY == 0x08000040);

/** Destroys a conversion, also when a call of the VM or the log throws. */
struct AdminConversionDeleter {
	void operator()(OpenTTDRustAdminConversion *engine) const { openttd_rust_admin_conversion_destroy(engine); }
};
using AdminConversion = std::unique_ptr<OpenTTDRustAdminConversion, AdminConversionDeleter>;

/**
 * Run a conversion.
 * @param engine The conversion.
 * @param vm The VM to operate on.
 * @return Whether a conversion to JSON was successful.
 */
static bool RunAdminConversion(const AdminConversion &engine, HSQUIRRELVM vm)
{
	uint64_t response = 0;
	std::string_view text;
	for (;;) {
		const OpenTTDRustAdminAction action = openttd_rust_admin_conversion_advance(engine.get(), response, RustByteSpan(text));
		response = 0;
		text = {};
		switch (action.kind) {
			case OTTD_ADMIN_DONE: return action.value != 0;
			case OTTD_ADMIN_GET_TYPE: response = sq_gettype(vm, action.value); break;
			case OTTD_ADMIN_GET_BOOL: {
				SQBool value;
				sq_getbool(vm, action.value, &value);
				response = value;
				break;
			}
			case OTTD_ADMIN_GET_INTEGER: {
				SQInteger value;
				sq_getinteger(vm, action.value, &value);
				response = static_cast<uint64_t>(value);
				break;
			}
			case OTTD_ADMIN_GET_STRING: sq_getstring(vm, action.value, text); break;
			case OTTD_ADMIN_KEY_TO_STRING:
				sq_tostring(vm, -2);
				sq_getstring(vm, -1, text);
				break;
			case OTTD_ADMIN_NEXT: response = SQ_SUCCEEDED(sq_next(vm, action.value)) ? 1 : 0; break;
			case OTTD_ADMIN_POP: sq_pop(vm, action.value); break;
			case OTTD_ADMIN_GET_TOP: response = static_cast<uint64_t>(sq_gettop(vm)); break;
			case OTTD_ADMIN_SET_TOP: sq_settop(vm, action.value); break;
			case OTTD_ADMIN_PUSH_NULL: sq_pushnull(vm); break;
			case OTTD_ADMIN_PUSH_BOOL: sq_pushbool(vm, action.value); break;
			case OTTD_ADMIN_PUSH_INTEGER: sq_pushinteger(vm, action.value); break;
			case OTTD_ADMIN_PUSH_STRING: sq_pushstring(vm, RustByteSpanView(action.bytes)); break;
			case OTTD_ADMIN_NEW_TABLE: sq_newtable(vm); break;
			case OTTD_ADMIN_NEW_ARRAY: sq_newarray(vm, 0); break;
			case OTTD_ADMIN_RAW_SET: sq_rawset(vm, -3); break;
			case OTTD_ADMIN_ARRAY_APPEND: sq_arrayappend(vm, -2); break;
			case OTTD_ADMIN_LOG_ERROR: ScriptLog::Error(std::string{RustByteSpanView(action.bytes)}); break;
			default: NOT_REACHED();
		}
	}
}

/**
 * Convert a Squirrel structure into a JSON text.
 * @param vm The VM to operate on.
 * @param index The index we are currently working for.
 * @param depth The current depth in the squirrel struct.
 * @return The text, or std::nullopt if the conversion was not successful.
 * @note Throws a JsonError when a string is not UTF-8.
 */
std::optional<std::string> ScriptAdminMakeJSON(HSQUIRRELVM vm, SQInteger index, int depth)
{
	AdminConversion engine{openttd_rust_admin_conversion_make_json(index, depth)};
	if (!RunAdminConversion(engine, vm)) return std::nullopt;

	std::string text;
	if (openttd_rust_admin_conversion_dump(engine.get(), RustStringAppend, &text) == 0) throw JsonError(text);
	return text;
}

/**
 * Convert a JSON text to a Squirrel object, and push that, or null when it cannot be converted.
 * @param vm The VM to operate on.
 * @param text The JSON text.
 */
void ScriptAdminGetObject(HSQUIRRELVM vm, std::string_view text)
{
	AdminConversion engine{openttd_rust_admin_conversion_get_object(RustByteSpan(text))};
	RunAdminConversion(engine, vm);
}
