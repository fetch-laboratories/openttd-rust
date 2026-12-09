/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_list.cpp Implementation of ScriptList. */

#include "../../stdafx.h"
#include "script_list.hpp"
#include "../../debug.h"
#include "../../script/squirrel.hpp"
#include "../../rust/script_list_table.h"

#include "../../safeguards.h"


static_assert(sizeof(SQInteger) == sizeof(int64_t) && std::is_signed_v<SQInteger>);
static_assert(sizeof(int) == sizeof(int32_t));

static_assert(sizeof(SQRESULT) == sizeof(int64_t) && std::is_signed_v<SQRESULT>);
static_assert(sizeof(SQBool) == sizeof(uint64_t) && std::is_unsigned_v<SQBool>);
static_assert(OT_NULL == 0x01000001 && OT_INTEGER == 0x05000002 && OT_BOOL == 0x01000008);
static_assert(OT_TABLE == 0x0A000020 && OT_ARRAY == 0x08000040);
static_assert(OT_CLOSURE == 0x08000100 && OT_NATIVECLOSURE == 0x08000200);
static_assert(SQ_ERROR == -1 && SQTrue == 1 && SQFalse == 0);

SQInteger ScriptList::VMControl::Drive()
{
	this->needs_index = false;
	for (;;) {
		OpenTTDListControlAction action{};
		this->step(&this->control, this->list->owner.get(), &this->input, &action);
		this->input = {};
		std::string_view message(reinterpret_cast<const char *>(action.message), action.message_size);
		/* No Rust frame or borrow is live while these VM operations and scopes run, so an
		 * exception leaves the VM stack and the list as the original leaves them. */
		switch (action.kind) {
			case LC_RETURN: return action.a;
			case LC_ITEM: return 0;
			case LC_INDEX: this->needs_index = true; return 0;
			case LC_TOP: this->input.a = sq_gettop(this->vm); break;
			case LC_TYPE: this->input.kind = static_cast<uint32_t>(sq_gettype(this->vm, action.a)); break;
			case LC_GET_INT: {
				SQInteger value;
				if (SQ_SUCCEEDED(sq_getinteger(this->vm, action.a, &value))) this->input.a = value;
				break;
			}
			case LC_GET_BOOL: {
				SQBool value;
				sq_getbool(this->vm, action.a, &value);
				this->input.flag = value;
				break;
			}
			case LC_GET_PAIR: {
				/* LoadObject ignores both getters' results; a non-integer side, which its
				 * type test lets through beside an integer, leaves its local uninitialised
				 * as the original does. */
				SQInteger key, value;
				sq_getinteger(this->vm, -2, &key);
				sq_getinteger(this->vm, -1, &value);
				this->input.a = key;
				this->input.b = value;
				break;
			}
			case LC_PUSH: sq_push(this->vm, action.a); break;
			case LC_ROOT: sq_pushroottable(this->vm); break;
			case LC_PUSH_INT: sq_pushinteger(this->vm, action.a); break;
			case LC_PUSH_BOOL: sq_pushbool(this->vm, action.a != 0 ? SQTrue : SQFalse); break;
			case LC_PUSH_NULL: sq_pushnull(this->vm); break;
			case LC_PUSH_STRING: sq_pushstring(this->vm, message); break;
			case LC_NEW_ARRAY: sq_newarray(this->vm, action.a); break;
			case LC_NEW_TABLE: sq_newtable(this->vm); break;
			case LC_APPEND: sq_arrayappend(this->vm, action.a); break;
			case LC_RAW_SET: sq_rawset(this->vm, action.a); break;
			case LC_NEXT: this->input.flag = SQ_SUCCEEDED(sq_next(this->vm, action.a)); break;
			case LC_POP: sq_pop(this->vm, action.a); break;
			case LC_POP_TOP: sq_poptop(this->vm); break;
			case LC_CALL: this->input.flag = SQ_SUCCEEDED(sq_call(this->vm, action.a, SQTrue, SQFalse)); break;
			case LC_CHARGE: Squirrel::DecreaseOps(this->vm, static_cast<int>(action.a)); break;
			case LC_DISABLE: this->disabler.emplace(); break;
			case LC_LIMIT: this->limiter.emplace(this->vm, action.a, message); break;
			case LC_THROW_RESULT: throw static_cast<SQInteger>(action.a);
			case LC_ERROR: return sq_throwerror(this->vm, message);
			case LC_THROW_ERROR: throw sq_throwerror(this->vm, message);
			default: NOT_REACHED();
		}
	}
}

void ScriptList::VMControl::Item()
{
	this->input.flag = 1;
	this->Drive();
}

void ScriptList::VMControl::Index(SQInteger index)
{
	this->input.a = index;
	this->Drive();
}

void ScriptList::VMControl::Finish()
{
	this->input.flag = 0;
	this->Drive();
}

/** The Squirrel calls of the Rust `_get` and `_nexti`. */
static const OpenTTDScriptListServices _script_list_services{
	.getinteger = [](HSQUIRRELVM vm, int64_t idx, int64_t *i) noexcept -> int64_t {
		SQInteger value = *i;
		SQRESULT result = sq_getinteger(vm, idx, &value);
		*i = value;
		return result;
	},
	.gettype = [](HSQUIRRELVM vm, int64_t idx) noexcept { return static_cast<uint32_t>(sq_gettype(vm, idx)); },
	.pushinteger = [](HSQUIRRELVM vm, int64_t n) noexcept { sq_pushinteger(vm, n); },
	.pushnull = [](HSQUIRRELVM vm) noexcept { sq_pushnull(vm); },
};

bool ScriptList::SaveObject(HSQUIRRELVM vm)
{
	return VMControl(vm, this, openttd_rust_list_save_object_step).Drive() != 0;
}

bool ScriptList::LoadObject(HSQUIRRELVM vm)
{
	return VMControl(vm, this, openttd_rust_list_load_object_step).Drive() != 0;
}

ScriptObject *ScriptList::CloneObject()
{
	ScriptList *clone = new ScriptList();
	clone->CopyList(this);
	return clone;
}

void ScriptList::CopyList(const ScriptList *list)
{
	openttd_rust_list_copy_list(this->owner.get(), list->owner.get());
}

ScriptList::ScriptList() : owner(openttd_rust_list_new(), openttd_rust_list_destroy) {}

ScriptList::~ScriptList()
{
}

bool ScriptList::HasItem(SQInteger item)
{
	return openttd_rust_list_has_item(this->owner.get(), item) != 0;
}

void ScriptList::Clear()
{
	openttd_rust_list_clear(this->owner.get());
}

void ScriptList::AddItem(SQInteger item, SQInteger value)
{
	openttd_rust_list_add_item(this->owner.get(), item, value);
}

void ScriptList::RemoveItem(SQInteger item)
{
	openttd_rust_list_remove_item(this->owner.get(), item);
}

SQInteger ScriptList::Begin()
{
	return openttd_rust_list_begin(this->owner.get());
}

SQInteger ScriptList::Next()
{
	return openttd_rust_list_next(this->owner.get());
}

bool ScriptList::IsEmpty()
{
	return openttd_rust_list_is_empty(this->owner.get()) != 0;
}

bool ScriptList::IsEnd()
{
	return openttd_rust_list_is_end(this->owner.get()) != 0;
}

SQInteger ScriptList::Count()
{
	return openttd_rust_list_count(this->owner.get());
}

SQInteger ScriptList::GetValue(SQInteger item)
{
	return openttd_rust_list_get_value(this->owner.get(), item);
}

bool ScriptList::SetValue(SQInteger item, SQInteger value)
{
	return openttd_rust_list_set_value(this->owner.get(), item, value) != 0;
}

void ScriptList::Sort(SorterType sorter, bool ascending)
{
	openttd_rust_list_sort(this->owner.get(), sorter, ascending);
}

void ScriptList::AddList(ScriptList *list)
{
	openttd_rust_list_add_list(this->owner.get(), list->owner.get());
}

void ScriptList::SwapList(ScriptList *list)
{
	openttd_rust_list_swap_list(this->owner.get(), list->owner.get());
}

void ScriptList::RemoveAboveValue(SQInteger value)
{
	openttd_rust_list_remove_above_value(this->owner.get(), value);
}

void ScriptList::RemoveBelowValue(SQInteger value)
{
	openttd_rust_list_remove_below_value(this->owner.get(), value);
}

void ScriptList::RemoveBetweenValue(SQInteger start, SQInteger end)
{
	openttd_rust_list_remove_between_value(this->owner.get(), start, end);
}

void ScriptList::RemoveValue(SQInteger value)
{
	openttd_rust_list_remove_value(this->owner.get(), value);
}

void ScriptList::RemoveTop(SQInteger count)
{
	openttd_rust_list_remove_top(this->owner.get(), count);
}

void ScriptList::RemoveBottom(SQInteger count)
{
	openttd_rust_list_remove_bottom(this->owner.get(), count);
}

void ScriptList::RemoveList(ScriptList *list)
{
	openttd_rust_list_remove_list(this->owner.get(), list->owner.get());
}

void ScriptList::KeepAboveValue(SQInteger value)
{
	openttd_rust_list_keep_above_value(this->owner.get(), value);
}

void ScriptList::KeepBelowValue(SQInteger value)
{
	openttd_rust_list_keep_below_value(this->owner.get(), value);
}

void ScriptList::KeepBetweenValue(SQInteger start, SQInteger end)
{
	openttd_rust_list_keep_between_value(this->owner.get(), start, end);
}

void ScriptList::KeepValue(SQInteger value)
{
	openttd_rust_list_keep_value(this->owner.get(), value);
}

void ScriptList::KeepTop(SQInteger count)
{
	openttd_rust_list_keep_top(this->owner.get(), count);
}

void ScriptList::KeepBottom(SQInteger count)
{
	openttd_rust_list_keep_bottom(this->owner.get(), count);
}

void ScriptList::KeepList(ScriptList *list)
{
	openttd_rust_list_keep_list(this->owner.get(), list->owner.get());
}

SQInteger ScriptList::_get(HSQUIRRELVM vm)
{
	return openttd_rust_list__get(&_script_list_services, vm, this->owner.get());
}

SQInteger ScriptList::_set(HSQUIRRELVM vm)
{
	return VMControl(vm, this, openttd_rust_list__set_step).Drive();
}

SQInteger ScriptList::_nexti(HSQUIRRELVM vm)
{
	return openttd_rust_list__nexti(&_script_list_services, vm, this->owner.get());
}

SQInteger ScriptList::Valuate(HSQUIRRELVM vm)
{
	return VMControl(vm, this, openttd_rust_list_valuate_step).Drive();
}
