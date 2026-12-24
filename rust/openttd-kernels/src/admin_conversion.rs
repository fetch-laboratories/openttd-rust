/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The conversions between Squirrel values and JSON of the admin port: `ScriptAdminMakeJSON`
//! (`script_admin.cpp`), and `ScriptEventAdminPort::GetObject` with
//! `ScriptEventAdminPortReadValue` (`script_event_types.cpp`).
//!
//! A call of the Squirrel VM or the script log can throw a native exception, which must not
//! cross a Rust frame. So a conversion is an engine: it returns the next such call as an
//! [`AdminAction`], and C++ runs it between two Rust calls. The JSON values stay here.
//!
//! The contract of the exports: a handle is a live engine from one of the create exports,
//! accessed by one call at a time, and destroyed once. A string of an action lives until the
//! engine advances; a string the VM returns is read while the VM still holds it.

use std::collections::{BTreeMap, btree_map};
use std::ffi::c_void;

use crate::json::{self, Value};
use crate::news_func::Sink;
use crate::script_host::SQUIRREL_MAX_DEPTH;
use crate::services::ByteSpan;
use crate::squirrel::SQObjectType;

crate::abi::shared_records! {
    fn abi_record;
    /// A call for C++ to run, whose result the next advance takes.
    #[derive(Clone, Copy)]
    "OpenTTDRustAdminAction" ["admin_conversion"] => pub struct AdminAction {
        /// The string of the call.
        pub bytes: ByteSpan => "OpenTTDByteSpan",
        /// The integer of the call: a stack index, a count, a stack top or the integer or
        /// boolean to push.
        pub value: i64,
        /// Which call, an `OpenTTDRustAdminOperation`.
        pub kind: u8,
    }
}

const DONE: u8 = 0;
const GET_TYPE: u8 = 1;
const GET_BOOL: u8 = 2;
const GET_INTEGER: u8 = 3;
const GET_STRING: u8 = 4;
const KEY_TO_STRING: u8 = 5;
const NEXT: u8 = 6;
const POP: u8 = 7;
const GET_TOP: u8 = 8;
const SET_TOP: u8 = 9;
const PUSH_NULL: u8 = 10;
const PUSH_BOOL: u8 = 11;
const PUSH_INTEGER: u8 = 12;
const PUSH_STRING: u8 = 13;
const NEW_TABLE: u8 = 14;
const NEW_ARRAY: u8 = 15;
const RAW_SET: u8 = 16;
const ARRAY_APPEND: u8 = 17;
const LOG_ERROR: u8 = 18;

impl AdminAction {
    /// A call without operands.
    const fn of(kind: u8) -> Self {
        Self::with(kind, 0)
    }

    /// A call with an integer.
    const fn with(kind: u8, value: i64) -> Self {
        Self {
            bytes: ByteSpan::EMPTY,
            value,
            kind,
        }
    }

    /// `ScriptLog::Error(message)`.
    const fn log_error(message: &'static str) -> Self {
        Self {
            bytes: ByteSpan::of(message.as_bytes()),
            value: 0,
            kind: LOG_ERROR,
        }
    }
}

/// One conversion.
pub enum Engine {
    /// From Squirrel to JSON.
    MakeJson(MakeJson),
    /// From JSON to Squirrel.
    GetObject(GetObject),
}

/// `ScriptAdminMakeJSON`: convert a Squirrel structure into a JSON object.
pub struct MakeJson {
    step: MakeStep,
    /// The arrays and tables whose loops are running, the outermost first.
    open: Vec<OpenContainer>,
    /// The index that the original's outermost call has.
    index: i64,
    /// The depth of the call that runs or that is next.
    depth: i32,
    result: Option<Value>,
}

/// An array or a table whose elements are being converted.
struct OpenContainer {
    /// `json`: what is converted so far.
    json: Value,
    /// `key`: the key of a table's pair.
    key: Vec<u8>,
}

/// Where `ScriptAdminMakeJSON` goes on after a call.
enum MakeStep {
    /// At the start of a call.
    Enter,
    /// After `sq_gettype`.
    Typed,
    /// After the call that gets the value of this type.
    Scalar(SQObjectType),
    /// At the condition of the loop.
    Loop,
    /// After `sq_next`.
    Next,
    /// After `sq_getstring` of the pair's key.
    Key,
    /// At the return of a call, with what it converted or `None` for false.
    Return(Option<Value>),
    /// After the pop of a pair whose value a call converted.
    PairPopped(Option<Value>),
    /// After the pop of the iterator, at the return of true or false.
    IteratorPopped(bool),
}

impl MakeJson {
    fn new(index: i64, depth: i32) -> Self {
        Self {
            step: MakeStep::Enter,
            open: Vec::new(),
            index,
            depth,
            result: None,
        }
    }

    /// The index of the value that the innermost of `calls` nested calls converts: a nested
    /// call always converts the value on top.
    fn index(&self, calls: usize) -> i64 {
        if calls == 1 { self.index } else { -1 }
    }

    /// Return to `step` after `action`.
    fn then(&mut self, step: MakeStep, action: AdminAction) -> AdminAction {
        self.step = step;
        action
    }

    fn advance(&mut self, response: u64, bytes: &[u8]) -> AdminAction {
        loop {
            match std::mem::replace(&mut self.step, MakeStep::Enter) {
                MakeStep::Enter => {
                    if self.depth.cast_unsigned() == SQUIRREL_MAX_DEPTH {
                        // SQUIRREL_MAX_DEPTH = 25
                        return self.then(
                            MakeStep::Return(None),
                            AdminAction::log_error(
                                "Send parameters can only be nested to 25 deep. No data sent.",
                            ),
                        );
                    }
                    let index = self.index(self.open.len() + 1);
                    return self.then(MakeStep::Typed, AdminAction::with(GET_TYPE, index));
                }
                MakeStep::Typed => {
                    let index = self.index(self.open.len() + 1);
                    let r#type = u32::try_from(response).map(SQObjectType::from_underlying);
                    let json = match r#type {
                        Ok(r#type @ SQObjectType::OT_INTEGER) => {
                            let step = MakeStep::Scalar(r#type);
                            return self.then(step, AdminAction::with(GET_INTEGER, index));
                        }
                        Ok(r#type @ SQObjectType::OT_STRING) => {
                            let step = MakeStep::Scalar(r#type);
                            return self.then(step, AdminAction::with(GET_STRING, index));
                        }
                        Ok(r#type @ SQObjectType::OT_BOOL) => {
                            let step = MakeStep::Scalar(r#type);
                            return self.then(step, AdminAction::with(GET_BOOL, index));
                        }
                        Ok(SQObjectType::OT_ARRAY) => Value::Array(Vec::new()),
                        Ok(SQObjectType::OT_TABLE) => Value::Object(BTreeMap::new()),
                        Ok(SQObjectType::OT_NULL) => {
                            self.step = MakeStep::Return(Some(Value::Null));
                            continue;
                        }
                        _ => {
                            return self.then(
                                MakeStep::Return(None),
                                AdminAction::log_error(
                                    "You tried to send an unsupported type. No data sent.",
                                ),
                            );
                        }
                    };
                    self.open.push(OpenContainer {
                        json,
                        key: Vec::new(),
                    });
                    self.depth = self.depth.wrapping_add(1);
                    return self.then(MakeStep::Loop, AdminAction::of(PUSH_NULL));
                }
                MakeStep::Scalar(r#type) => {
                    self.step = MakeStep::Return(Some(match r#type {
                        SQObjectType::OT_INTEGER => Value::NumberInteger(response.cast_signed()),
                        SQObjectType::OT_BOOL => Value::Boolean(response != 0),
                        _ => Value::String(bytes.to_vec()),
                    }));
                }
                MakeStep::Loop => {
                    let index = self.index(self.open.len()).wrapping_sub(1);
                    return self.then(MakeStep::Next, AdminAction::with(NEXT, index));
                }
                MakeStep::Next => {
                    if response == 0 {
                        return self.then(MakeStep::IteratorPopped(true), AdminAction::with(POP, 1));
                    }
                    if let Some(OpenContainer {
                        json: Value::Object(_),
                        ..
                    }) = self.open.last()
                    {
                        return self.then(MakeStep::Key, AdminAction::of(KEY_TO_STRING));
                    }
                    self.step = MakeStep::Enter;
                }
                MakeStep::Key => {
                    if let Some(container) = self.open.last_mut() {
                        container.key = bytes.to_vec();
                    }
                    return self.then(MakeStep::Enter, AdminAction::with(POP, 1));
                }
                MakeStep::Return(value) => {
                    if !self.open.is_empty() {
                        return self.then(MakeStep::PairPopped(value), AdminAction::with(POP, 2));
                    }
                    let done = AdminAction::with(DONE, i64::from(value.is_some()));
                    self.result = value;
                    return done;
                }
                MakeStep::PairPopped(None) => {
                    return self.then(MakeStep::IteratorPopped(false), AdminAction::with(POP, 1));
                }
                MakeStep::PairPopped(Some(value)) => {
                    if let Some(OpenContainer { json, key }) = self.open.last_mut() {
                        match json {
                            Value::Object(members) => {
                                members.insert(std::mem::take(key), Box::new(value));
                            }
                            Value::Array(elements) => elements.push(value),
                            _ => {}
                        }
                    }
                    self.step = MakeStep::Loop;
                }
                MakeStep::IteratorPopped(result) => {
                    let json = self.open.pop().map(|container| container.json);
                    self.depth = self.depth.wrapping_sub(1);
                    self.step = MakeStep::Return(json.filter(|_| result));
                }
            }
        }
    }
}

/// `ScriptEventAdminPort::GetObject`: convert a JSON text to a Squirrel object.
pub struct GetObject {
    step: ReadStep,
    /// The arrays and objects whose loops are running, the outermost first.
    open: Vec<OpenLoop>,
    /// The string of the last action.
    bytes: Vec<u8>,
    /// `top`: the stack to go back to when the conversion fails.
    top: i64,
}

/// The rest of a loop over an array or an object.
enum OpenLoop {
    Array(std::vec::IntoIter<Value>),
    Object(btree_map::IntoIter<Vec<u8>, Box<Value>>),
}

/// Where `GetObject` and `ScriptEventAdminPortReadValue` go on after a call.
enum ReadStep {
    /// At the start of `GetObject`.
    Root(Value),
    /// After `sq_gettop`.
    Topped(Value),
    /// At the start of a call that reads the value.
    Read(Value),
    /// At the condition of the loop.
    Loop,
    /// At the return of true, with the value on the stack.
    Pushed,
    /// After `sq_settop`.
    Rewound,
    /// After the log of an error.
    Logged,
    /// At the end, with the object or null on the stack.
    Done,
}

impl GetObject {
    /// A text that is not JSON gives a value that is not an object, as the library's
    /// discarded value is not.
    fn new(text: &[u8]) -> Self {
        Self {
            step: ReadStep::Root(json::parse(text).unwrap_or_default()),
            open: Vec::new(),
            bytes: Vec::new(),
            top: 0,
        }
    }

    /// Return to `step` after `action`.
    fn then(&mut self, step: ReadStep, action: AdminAction) -> AdminAction {
        self.step = step;
        action
    }

    /// Return to `step` after `sq_pushstring(vm, string)`.
    fn push_string(&mut self, step: ReadStep, string: Vec<u8>) -> AdminAction {
        self.bytes = string;
        let action = AdminAction {
            bytes: ByteSpan::of(&self.bytes),
            ..AdminAction::of(PUSH_STRING)
        };
        self.then(step, action)
    }

    /// `ScriptEventAdminPortReadValue` up to its first call: convert a JSON part for Squirrel.
    fn read(&mut self, mut json: Value) -> AdminAction {
        let action = match &mut json {
            Value::Null => AdminAction::of(PUSH_NULL),
            Value::Boolean(value) => AdminAction::with(PUSH_BOOL, i64::from(*value)),
            Value::String(value) => {
                let value = std::mem::take(value);
                return self.push_string(ReadStep::Pushed, value);
            }
            Value::NumberInteger(value) => AdminAction::with(PUSH_INTEGER, *value),
            Value::NumberUnsigned(value) => AdminAction::with(PUSH_INTEGER, value.cast_signed()),
            Value::Object(members) => {
                let members = std::mem::take(members).into_iter();
                self.open.push(OpenLoop::Object(members));
                return self.then(ReadStep::Loop, AdminAction::of(NEW_TABLE));
            }
            Value::Array(elements) => {
                let elements = std::mem::take(elements).into_iter();
                self.open.push(OpenLoop::Array(elements));
                return self.then(ReadStep::Loop, AdminAction::of(NEW_ARRAY));
            }
            // These types are not supported by Squirrel.
            Value::NumberFloat(_) => {
                self.open.clear();
                // Rewind the stack, removing anything that might be left on top.
                return self.then(ReadStep::Rewound, AdminAction::with(SET_TOP, self.top));
            }
        };
        self.then(ReadStep::Pushed, action)
    }

    fn advance(&mut self, response: u64) -> AdminAction {
        loop {
            match std::mem::replace(&mut self.step, ReadStep::Done) {
                ReadStep::Root(json) => {
                    if matches!(json, Value::Object(_)) {
                        return self.then(ReadStep::Topped(json), AdminAction::of(GET_TOP));
                    }
                    return self.then(
                        ReadStep::Logged,
                        AdminAction::log_error(
                            "The root element in the JSON data from AdminPort has to be an object.",
                        ),
                    );
                }
                ReadStep::Topped(json) => {
                    self.top = response.cast_signed();
                    self.step = ReadStep::Read(json);
                }
                ReadStep::Read(json) => return self.read(json),
                ReadStep::Loop => match self.open.last_mut() {
                    Some(OpenLoop::Object(members)) => {
                        if let Some((key, value)) = members.next() {
                            return self.push_string(ReadStep::Read(*value), key);
                        }
                        self.open.pop();
                        self.step = ReadStep::Pushed;
                    }
                    Some(OpenLoop::Array(elements)) => {
                        if let Some(value) = elements.next() {
                            self.step = ReadStep::Read(value);
                        } else {
                            self.open.pop();
                            self.step = ReadStep::Pushed;
                        }
                    }
                    None => {}
                },
                ReadStep::Pushed => {
                    let kind = match self.open.last() {
                        Some(OpenLoop::Object(_)) => RAW_SET,
                        Some(OpenLoop::Array(_)) => ARRAY_APPEND,
                        None => continue,
                    };
                    return self.then(ReadStep::Loop, AdminAction::of(kind));
                }
                ReadStep::Rewound => {
                    return self.then(
                        ReadStep::Logged,
                        AdminAction::log_error("Received invalid JSON data from AdminPort."),
                    );
                }
                ReadStep::Logged => return self.then(ReadStep::Done, AdminAction::of(PUSH_NULL)),
                ReadStep::Done => return AdminAction::of(DONE),
            }
        }
    }
}

/// An engine for `ScriptAdminMakeJSON(json, vm, index, depth)`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_admin_conversion_make_json(index: i64, depth: i32) -> *mut Engine {
    Box::into_raw(Box::new(Engine::MakeJson(MakeJson::new(index, depth))))
}

/// An engine for `ScriptEventAdminPort::GetObject(vm)` of an event with this text.
///
/// # Safety
/// `text` is readable for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export that reads the caller's text")]
pub unsafe extern "C" fn openttd_rust_admin_conversion_get_object(text: ByteSpan) -> *mut Engine {
    // SAFETY: This function's contract.
    let text = unsafe { text.bytes() };
    Box::into_raw(Box::new(Engine::GetObject(GetObject::new(text))))
}

/// The conversion's next call, for C++ to run after this returns. `response` and `bytes` are
/// the integer and the string that the last call gave, or zero and an empty span.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over its handle")]
pub unsafe extern "C" fn openttd_rust_admin_conversion_advance(
    engine: *mut Engine,
    response: u64,
    bytes: ByteSpan,
) -> AdminAction {
    // SAFETY: The module's contract.
    match unsafe { &mut *engine } {
        // SAFETY: The module's contract.
        Engine::MakeJson(engine) => engine.advance(response, unsafe { bytes.bytes() }),
        Engine::GetObject(engine) => engine.advance(response),
    }
}

/// `json.dump()` of the JSON that `ScriptAdminMakeJSON` made: 1 with the text written to
/// `sink`, or 0 with the message of the exception that the caller throws.
///
/// # Safety
/// The module's contract; `sink` appends to `target` during the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over its handle")]
pub unsafe extern "C" fn openttd_rust_admin_conversion_dump(
    engine: *const Engine,
    sink: Sink,
    target: *mut c_void,
) -> u8 {
    // SAFETY: The module's contract.
    let result = match unsafe { &*engine } {
        Engine::MakeJson(engine) => engine.result.as_ref(),
        Engine::GetObject(_) => None,
    };
    json::write_dump(result.unwrap_or(&Value::Null), -1, sink, target)
}

/// Destroy an engine, wherever its conversion is, without a call of the VM.
///
/// # Safety
/// The module's contract; this ends the engine's life.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export that takes back its handle")]
pub unsafe extern "C" fn openttd_rust_admin_conversion_destroy(engine: *mut Engine) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(engine) });
}

#[cfg(test)]
mod tests;
