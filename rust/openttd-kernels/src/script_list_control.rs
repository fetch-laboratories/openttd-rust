/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The `ScriptList` bodies that call the Squirrel VM.
//!
//! `Valuate`, the filtered `FillList`, `SaveObject`, `LoadObject` and `_set` call VM
//! functions that can throw through them in ordinary play: script code under `sq_call`
//! raises `Script_FatalError` or `Script_Suspend`, and every VM allocation goes through
//! `ScriptAllocator`, which raises `Script_FatalError` at the script's memory limit. Each is
//! therefore a resumable body: a step returns one [`Action`], which the native
//! `ScriptList::VMControl::Drive` performs with no Rust frame on the stack, and the next
//! step reads its result from [`Input`]. The step resumes at `control.phase`; each phase
//! carries the comment of the original operation it performs.
//!
//! `_get` and `_nexti` are entered through `SQVM::CallNative`, which reserves
//! `MIN_STACK_OVERHEAD` slots before them, and each pushes one scalar, so none of their
//! VM calls allocates or throws: they call the VM directly through [`Services`].
//!
//! The step exports receive a zero-initialised or previously stepped `control` held by the
//! native driver, the list owner of the calling `ScriptList` (see the parent module) and
//! the driver's `input` and `action`, all live, aligned and disjoint. Each copies `*input`
//! before it borrows the control and the list, and both borrows end before it returns.
//! The direct exports receive a `Services` table that lives for the call and the calling
//! `HSQUIRRELVM`; no leaf reenters the list.

use super::{Action, Control, Input, List, MAX_VALUATE_OPS};
use crate::services_assert;
use crate::squirrel::{SQ_ERROR, SQInteger, SQObjectType, SQTrue, SqVm};
use std::ops::Bound::{Excluded, Unbounded};
use std::ptr;

// The native driver's actions, mirroring `OpenTTDListControlActionKind`.
const RETURN: u32 = 0;
const TOP: u32 = 1;
const TYPE: u32 = 2;
const GET_INT: u32 = 3;
const GET_BOOL: u32 = 4;
const PUSH: u32 = 5;
const ROOT: u32 = 6;
const PUSH_INT: u32 = 7;
const PUSH_BOOL: u32 = 8;
const PUSH_NULL: u32 = 9;
const PUSH_STRING: u32 = 10;
const NEW_ARRAY: u32 = 11;
const NEW_TABLE: u32 = 12;
const APPEND: u32 = 13;
const RAW_SET: u32 = 14;
const NEXT: u32 = 15;
const POP: u32 = 16;
const POP_TOP: u32 = 17;
const CALL: u32 = 18;
const CHARGE: u32 = 19;
const DISABLE: u32 = 20;
const LIMIT: u32 = 21;
const ERROR: u32 = 22;
const THROW_RESULT: u32 = 23;
const ITEM: u32 = 24;
const THROW_ERROR: u32 = 25;
const INDEX: u32 = 26;

/// The VM leaves of the direct bodies, filled by `script_list.cpp`. Its layout is
/// registered in the parent module.
#[repr(C)]
pub struct Services {
    /// `sq_getinteger`, returning its `SQRESULT`.
    pub getinteger: extern "C" fn(*mut SqVm, SQInteger, *mut SQInteger) -> SQInteger,
    /// `sq_gettype`.
    pub gettype: extern "C" fn(*mut SqVm, SQInteger) -> SQObjectType,
    /// `sq_pushinteger`.
    pub pushinteger: extern "C" fn(*mut SqVm, SQInteger),
    /// `sq_pushnull`.
    pub pushnull: extern "C" fn(*mut SqVm),
}

/// The error `Valuate` and the filtered `FillList` raise for a non-function valuator.
const INVALID_FUNCTION: &str = "parameter 1 has an invalid type (expected function)";

/// An action with an integer operand.
fn action(kind: u32, a: SQInteger) -> Action {
    Action {
        a,
        message: ptr::null(),
        message_size: 0,
        kind,
    }
}

/// An action with an integer operand and a text.
fn text(kind: u32, a: SQInteger, message: &'static str) -> Action {
    Action {
        a,
        message: message.as_ptr(),
        message_size: message.len(),
        kind,
    }
}

/// Resume at `phase` after the driver performs `action`.
fn at(control: &mut Control, phase: u8, action: Action) -> Action {
    control.phase = phase;
    action
}

/// `int nparam = sq_gettop(vm) - 1;`. The top is a nonnegative stack size, so the
/// subtraction cannot overflow.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the original's SQInteger to int conversion of nparam"
)]
fn nparam(top: SQInteger) -> i32 {
    (top - 1) as i32
}

/// The list's next item after the current one, or its first item.
fn next_entry(control: &Control, list: &List) -> Option<(SQInteger, SQInteger)> {
    if control.has_item {
        list.items.range((Excluded(control.item), Unbounded)).next()
    } else {
        list.items.first_key_value()
    }
    .map(|(&item, &value)| (item, value))
}

/// `ScriptList::Valuate`: give all items a value defined by the valuator you give.
#[allow(
    clippy::too_many_lines,
    reason = "one phase per VM call of the original body"
)]
fn valuate(control: &mut Control, list: &mut List, input: Input) -> Action {
    // VM stack slots take at least 8 bytes and the script's memory is capped, so `nparam`
    // plus the small constants below stays below `i32::MAX`.
    loop {
        match control.phase {
            0 => {
                list.modifications = list.modifications.wrapping_add(1);

                // The first parameter is the instance of ScriptList.
                return at(control, 1, action(TOP, 0));
            }
            1 => {
                control.nparam = nparam(input.a);

                if control.nparam < 1 {
                    return text(
                        ERROR,
                        0,
                        "You need to give at least a Valuator as parameter to ScriptList::Valuate",
                    );
                }

                // Make sure the valuator function is really a function, and not any
                // other type. It's parameter 2 for us, but for the user it's the
                // first parameter they give.
                return at(control, 2, action(TYPE, 2));
            }
            2 => {
                let valuator_type = input.kind;
                if valuator_type != SQObjectType::OT_CLOSURE
                    && valuator_type != SQObjectType::OT_NATIVECLOSURE
                {
                    return text(ERROR, 0, INVALID_FUNCTION);
                }

                // Don't allow docommand from a Valuator, as we can't resume in
                // mid C++-code.
                return at(control, 3, action(DISABLE, 0));
            }
            3 => {
                // Limit the total number of ops that can be consumed by a valuate operation.
                return at(
                    control,
                    4,
                    text(LIMIT, MAX_VALUATE_OPS, "valuator function"),
                );
            }
            4 => {
                // Push the function to call.
                return at(control, 5, action(PUSH, 2));
            }
            5 => {
                let Some((item, _)) = next_entry(control, list) else {
                    // Pop from the squirrel stack:
                    // 1. The root stable (as instance object).
                    // 2. The valuator function.
                    // 3. The parameters given to this function.
                    // 4. The ScriptList instance object.
                    return at(control, 6, action(POP, SQInteger::from(control.nparam + 3)));
                };
                control.item = item;
                control.has_item = true;

                // Check for changing of items.
                control.previous_modification_count = list.modifications;

                // Push the root table as instance object, this is what squirrel does for
                // meta-functions.
                return at(control, 7, action(ROOT, 0));
            }
            6 => return action(RETURN, 0),
            7 => {
                // Push all arguments for the valuator function.
                control.i = 0;
                return at(control, 8, action(PUSH_INT, control.item));
            }
            8 => {
                if control.i < control.nparam - 1 {
                    let index = control.i + 3;
                    control.i += 1;
                    return action(PUSH, SQInteger::from(index));
                }

                // Call the function. Squirrel pops all parameters and pushes the return
                // value.
                return at(
                    control,
                    9,
                    action(CALL, SQInteger::from(control.nparam + 1)),
                );
            }
            9 => {
                if input.flag == 0 {
                    return action(RETURN, SQ_ERROR);
                }

                // Retrieve the return value.
                return at(control, 10, action(TYPE, -1));
            }
            10 => match input.kind {
                SQObjectType::OT_INTEGER => return at(control, 11, action(GET_INT, -1)),
                SQObjectType::OT_BOOL => return at(control, 12, action(GET_BOOL, -1)),
                _ => {
                    // See below for explanation. The extra pop is the return value.
                    return at(
                        control,
                        13,
                        action(POP, SQInteger::from(control.nparam + 4)),
                    );
                }
            },
            11 => {
                control.value = input.a;
                control.phase = 14;
            }
            12 => {
                control.value = i64::from(input.flag != 0);
                control.phase = 14;
            }
            13 => {
                return text(
                    ERROR,
                    0,
                    "return value of valuator is not valid (not integer/bool)",
                );
            }
            14 => {
                // Was something changed?
                if control.previous_modification_count != list.modifications {
                    // See below for explanation. The extra pop is the return value.
                    return at(
                        control,
                        15,
                        action(POP, SQInteger::from(control.nparam + 4)),
                    );
                }

                list.set_value(control.item, control.value);

                // Pop the return value.
                return at(control, 16, action(POP_TOP, 0));
            }
            15 => {
                return text(
                    ERROR,
                    0,
                    "modifying valuated list outside of valuator function",
                );
            }
            16 => return at(control, 5, action(CHARGE, 5)),
            _ => services_assert::not_reached(),
        }
    }
}

/// `ScriptList::FillList(HSQUIRRELVM vm, ScriptList *list, ItemValid item_valid)`: fill
/// the list from the pool, filtered by the script's function if it gives one. The native
/// template iterates the pool and tests `item_valid`; it resumes this body with
/// `input.flag` set when a valid item follows and clear at the end, and answers each
/// `INDEX` with the item's index read at that point.
fn fill_list(control: &mut Control, list: &mut List, input: Input) -> Action {
    // VM stack slots take at least 8 bytes and the script's memory is capped, so `nparam`
    // plus the small constants below stays below `i32::MAX`.
    loop {
        match control.phase {
            0 => return at(control, 1, action(TOP, 0)),
            1 => {
                control.nparam = nparam(input.a);
                if control.nparam >= 1 {
                    // Make sure the filter function is really a function, and not any
                    // other type. It's parameter 2 for us, but for the user it's the
                    // first parameter they give.
                    return at(control, 2, action(TYPE, 2));
                }
                control.phase = 3;
            }
            2 => {
                let valuator_type = input.kind;
                if valuator_type != SQObjectType::OT_CLOSURE
                    && valuator_type != SQObjectType::OT_NATIVECLOSURE
                {
                    return text(THROW_ERROR, 0, INVALID_FUNCTION);
                }

                // Push the function to call.
                return at(control, 3, action(PUSH, 2));
            }
            3 => {
                // Don't allow docommand from a filter, as we can't resume in
                // mid C++-code.
                return at(control, 4, action(DISABLE, 0));
            }
            4 => {
                if control.nparam < 1 {
                    return at(control, 6, action(ITEM, 0));
                }
                // Limit the total number of ops that can be consumed by a filter operation,
                // if a filter function is present.
                return at(
                    control,
                    5,
                    text(LIMIT, MAX_VALUATE_OPS, "list filter function"),
                );
            }
            5 => return at(control, 6, action(ITEM, 0)),
            6 => {
                if input.flag == 0 {
                    if control.nparam < 1 {
                        return action(RETURN, 0);
                    }
                    // Pop the filter function.
                    return at(control, 7, action(POP_TOP, 0));
                }
                if control.nparam < 1 {
                    return at(control, 8, action(INDEX, 0));
                }
                // Push the root table as instance object, this is what squirrel does for
                // meta-functions.
                return at(control, 9, action(ROOT, 0));
            }
            7 => return action(RETURN, 0),
            8 => {
                list.add_item(input.a, 0);
                return at(control, 6, action(ITEM, 0));
            }
            9 => {
                // Push all arguments for the valuator function.
                return at(control, 10, action(INDEX, 0));
            }
            10 => {
                control.i = 0;
                return at(control, 11, action(PUSH_INT, input.a));
            }
            11 => {
                if control.i < control.nparam - 1 {
                    let index = control.i + 3;
                    control.i += 1;
                    return action(PUSH, SQInteger::from(index));
                }

                // Call the function. Squirrel pops all parameters and pushes the return
                // value.
                return at(
                    control,
                    12,
                    action(CALL, SQInteger::from(control.nparam + 1)),
                );
            }
            12 => {
                if input.flag == 0 {
                    return action(THROW_RESULT, SQ_ERROR);
                }

                // Retrieve the return value.
                return at(control, 13, action(TYPE, -1));
            }
            13 => {
                if input.kind == SQObjectType::OT_BOOL {
                    return at(control, 14, action(GET_BOOL, -1));
                }
                return text(
                    THROW_ERROR,
                    0,
                    "return value of filter is not valid (not bool)",
                );
            }
            14 => {
                control.value = i64::from(input.flag != 0);

                // Pop the return value.
                return at(control, 15, action(POP_TOP, 0));
            }
            15 => {
                if control.value != 0 {
                    return at(control, 8, action(INDEX, 0));
                }
                return at(control, 6, action(ITEM, 0));
            }
            _ => services_assert::not_reached(),
        }
    }
}

/// `ScriptList::SaveObject`.
fn save_object(control: &mut Control, list: &List) -> Action {
    match control.phase {
        0 => at(control, 1, text(PUSH_STRING, 0, "List")),
        1 => at(control, 2, action(NEW_ARRAY, 0)),
        2 => at(
            control,
            3,
            action(PUSH_INT, SQInteger::from(list.sorter_type.to_underlying())),
        ),
        3 => at(control, 4, action(APPEND, -2)),
        4 => at(
            control,
            5,
            action(PUSH_BOOL, i64::from(list.sort_ascending)),
        ),
        5 => at(control, 6, action(APPEND, -2)),
        6 => at(control, 7, action(NEW_TABLE, 0)),
        7 => {
            let Some((item, value)) = next_entry(control, list) else {
                return at(control, 10, action(APPEND, -2));
            };
            control.item = item;
            control.has_item = true;
            control.value = value;
            at(control, 8, action(PUSH_INT, item))
        }
        8 => at(control, 9, action(PUSH_INT, control.value)),
        9 => at(control, 7, action(RAW_SET, -3)),
        10 => action(RETURN, 1),
        _ => services_assert::not_reached(),
    }
}

/// `ScriptList::LoadObject`. `control.value` is the original's `type` and `control.order`
/// its `order`.
#[allow(
    clippy::too_many_lines,
    reason = "one phase per VM call of the original body"
)]
fn load_object(control: &mut Control, list: &mut List, input: Input) -> Action {
    match control.phase {
        0 => at(control, 1, action(TYPE, -1)),
        1 => {
            if input.kind != SQObjectType::OT_ARRAY {
                return action(RETURN, 0);
            }
            at(control, 2, action(PUSH_NULL, 0))
        }
        2 => at(control, 3, action(NEXT, -2)),
        3 => {
            if input.flag == 0 {
                return action(RETURN, 0);
            }
            at(control, 4, action(TYPE, -1))
        }
        4 => {
            if input.kind != SQObjectType::OT_INTEGER {
                return action(RETURN, 0);
            }
            at(control, 5, action(GET_INT, -1))
        }
        5 => {
            control.value = input.a;
            at(control, 6, action(POP, 2))
        }
        6 => at(control, 7, action(NEXT, -2)),
        7 => {
            if input.flag == 0 {
                return action(RETURN, 0);
            }
            at(control, 8, action(TYPE, -1))
        }
        8 => {
            if input.kind != SQObjectType::OT_BOOL {
                return action(RETURN, 0);
            }
            at(control, 9, action(GET_BOOL, -1))
        }
        9 => {
            control.order = input.flag;
            at(control, 10, action(POP, 2))
        }
        10 => at(control, 11, action(NEXT, -2)),
        11 => {
            if input.flag == 0 {
                return action(RETURN, 0);
            }
            at(control, 12, action(TYPE, -1))
        }
        12 => {
            if input.kind != SQObjectType::OT_TABLE {
                return action(RETURN, 0);
            }
            at(control, 13, action(PUSH_NULL, 0))
        }
        13 => at(control, 14, action(NEXT, -2)),
        14 => {
            if input.flag == 0 {
                return at(control, 18, action(POP, 3));
            }
            at(control, 15, action(TYPE, -2))
        }
        15 => {
            // The original's `&&` reads the value's type only for a non-integer key.
            if input.kind == SQObjectType::OT_INTEGER {
                return at(control, 17, action(GET_INT, -2));
            }
            at(control, 16, action(TYPE, -1))
        }
        16 => {
            if input.kind != SQObjectType::OT_INTEGER {
                return action(RETURN, 0);
            }
            at(control, 17, action(GET_INT, -2))
        }
        17 => {
            // `key`; the getter's result is ignored, as the original ignores it.
            control.item = input.a;
            at(control, 21, action(GET_INT, -1))
        }
        18 => at(control, 19, action(NEXT, -2)),
        19 => {
            if input.flag != 0 {
                return action(RETURN, 0);
            }
            at(control, 20, action(POP, 1))
        }
        20 => {
            list.sort(sorter_type(control.value), control.order == SQTrue);
            action(RETURN, 1)
        }
        21 => {
            // `value`; the getter's result is ignored, as the original ignores it.
            list.add_item(control.item, input.a);
            at(control, 13, action(POP, 2))
        }
        _ => services_assert::not_reached(),
    }
}

/// `static_cast<SorterType>(type)`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "LoadObject's static_cast<SorterType>(type) of an SQInteger"
)]
fn sorter_type(r#type: SQInteger) -> super::SorterType {
    super::SorterType::from_underlying(r#type as i32)
}

/// `ScriptList::_get`; Rust drops the leading underscore of the metamethod's name.
fn get(s: &Services, vm: *mut SqVm, list: &List) -> SQInteger {
    if (s.gettype)(vm, 2) != SQObjectType::OT_INTEGER {
        return SQ_ERROR;
    }

    let mut idx: SQInteger = 0;
    (s.getinteger)(vm, 2, &raw mut idx);

    let Some(&value) = list.items.get(&idx) else {
        return SQ_ERROR;
    };

    (s.pushinteger)(vm, value);
    1
}

/// `ScriptList::_set`; Rust drops the leading underscore of the metamethod's name.
fn set(control: &mut Control, list: &mut List, input: Input) -> Action {
    loop {
        match control.phase {
            0 => return at(control, 1, action(TYPE, 2)),
            1 => {
                if input.kind != SQObjectType::OT_INTEGER {
                    return action(RETURN, SQ_ERROR);
                }
                return at(control, 2, action(GET_INT, 2));
            }
            2 => {
                control.item = input.a;

                // Retrieve the return value.
                return at(control, 3, action(TYPE, 3));
            }
            3 => match input.kind {
                SQObjectType::OT_NULL => {
                    list.remove_item(control.item);
                    return action(RETURN, 0);
                }
                SQObjectType::OT_BOOL => return at(control, 4, action(GET_BOOL, 3)),
                SQObjectType::OT_INTEGER => return at(control, 5, action(GET_INT, 3)),
                _ => {
                    return text(ERROR, 0, "you can only assign integers to this list");
                }
            },
            4 => {
                control.value = i64::from(input.flag != 0);
                control.phase = 6;
            }
            5 => {
                control.value = input.a;
                control.phase = 6;
            }
            6 => {
                if !list.has_item(control.item) {
                    list.add_item(control.item, control.value);
                    return action(RETURN, 0);
                }

                list.set_value(control.item, control.value);
                return action(RETURN, 0);
            }
            _ => services_assert::not_reached(),
        }
    }
}

/// `ScriptList::_nexti`; Rust drops the leading underscore of the metamethod's name.
fn nexti(s: &Services, vm: *mut SqVm, list: &mut List) -> SQInteger {
    if (s.gettype)(vm, 2) == SQObjectType::OT_NULL {
        if list.is_empty() {
            (s.pushnull)(vm);
            return 1;
        }
        (s.pushinteger)(vm, list.begin());
        return 1;
    }

    let mut idx: SQInteger = 0;
    (s.getinteger)(vm, 2, &raw mut idx);

    let val = list.next();
    if list.is_end() {
        (s.pushnull)(vm);
        return 1;
    }

    (s.pushinteger)(vm, val);
    1
}

/// Run `body` for one step of a native `VMControl`.
///
/// # Safety
/// The module's step contract.
#[allow(unsafe_code, reason = "the step exports' shared pointer contract")]
unsafe fn step(
    body: fn(&mut Control, &mut List, Input) -> Action,
    control: *mut Control,
    list: *mut List,
    input: *const Input,
    action: *mut Action,
) {
    // SAFETY: module contract; the input is copied before any borrow is formed.
    let input = unsafe { input.read() };
    // SAFETY: module contract; both borrows end at the statement.
    let next = body(unsafe { &mut *control }, unsafe { &mut *list }, input);
    // SAFETY: module contract.
    unsafe { action.write(next) };
}

/// One step of `ScriptList::Valuate`.
/// # Safety
/// The module's step contract.
#[allow(unsafe_code, reason = "the native VMControl's step export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_valuate_step(
    control: *mut Control,
    list: *mut List,
    input: *const Input,
    action: *mut Action,
) {
    // SAFETY: caller contract.
    unsafe { step(valuate, control, list, input, action) };
}

/// One step of the filtered `ScriptList::FillList`.
/// # Safety
/// The module's step contract.
#[allow(unsafe_code, reason = "the native VMControl's step export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_fill_list_step(
    control: *mut Control,
    list: *mut List,
    input: *const Input,
    action: *mut Action,
) {
    // SAFETY: caller contract.
    unsafe { step(fill_list, control, list, input, action) };
}

/// One step of `ScriptList::SaveObject`.
/// # Safety
/// The module's step contract.
#[allow(unsafe_code, reason = "the native VMControl's step export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_save_object_step(
    control: *mut Control,
    list: *mut List,
    input: *const Input,
    action: *mut Action,
) {
    // SAFETY: caller contract.
    unsafe { step(|c, l, _| save_object(c, l), control, list, input, action) };
}

/// One step of `ScriptList::LoadObject`.
/// # Safety
/// The module's step contract.
#[allow(unsafe_code, reason = "the native VMControl's step export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list_load_object_step(
    control: *mut Control,
    list: *mut List,
    input: *const Input,
    action: *mut Action,
) {
    // SAFETY: caller contract.
    unsafe { step(load_object, control, list, input, action) };
}

/// One step of `ScriptList::_set`.
/// # Safety
/// The module's step contract.
#[allow(unsafe_code, reason = "the native VMControl's step export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list__set_step(
    control: *mut Control,
    list: *mut List,
    input: *const Input,
    action: *mut Action,
) {
    // SAFETY: caller contract.
    unsafe { step(set, control, list, input, action) };
}

/// `ScriptList::_get`.
/// # Safety
/// The module's direct contract; `list` is the parent module's list owner.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list__get(
    s: &Services,
    vm: *mut SqVm,
    list: *const List,
) -> SQInteger {
    // SAFETY: caller contract.
    get(s, vm, unsafe { &*list })
}

/// `ScriptList::_nexti`.
/// # Safety
/// The module's direct contract; `list` is the parent module's list owner.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_list__nexti(
    s: &Services,
    vm: *mut SqVm,
    list: *mut List,
) -> SQInteger {
    // SAFETY: caller contract.
    nexti(s, vm, unsafe { &mut *list })
}
