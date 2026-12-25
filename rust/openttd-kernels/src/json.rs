/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! JSON values, their parser and their writer, with the behaviour of the library the original
//! bundles, `nlohmann::json` 3.11.3 (`3rdparty/nlohmann/json.hpp`), where the game can see it:
//! which texts are accepted, and every byte of the text written.
//!
//! Strings and keys are bytes. The parser only accepts UTF-8, but native text reaches a value
//! unchecked, and only writing it fails. Members are ordered by the bytes of their keys.
//! [`dtoa`] writes the floating-point numbers.
//!
//! # Handles
//!
//! C++ holds values through `src/rust/json.hpp`: a root it owns, and pointers to the values
//! inside. The exports' contract: every pointer is to a live value of a root that nothing else
//! accesses during the call; every span is readable for the call. A member stays where it is
//! while its object gains others; appending to an array moves its elements, as
//! `std::vector` does. No borrow outlives its export.
//!
//! # Licence
//!
//! The parser and the writer are ported from the library, whose licence is:
//!
//! MIT License
//!
//! Copyright (c) 2013-2022 Niels Lohmann
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.

mod dtoa;

use crate::error_func::terminate;
use crate::news_func::Sink;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fmt;

/// A JSON value.
#[derive(Debug, Default)]
pub enum Value {
    /// Null value.
    #[default]
    Null,
    /// Boolean value.
    Boolean(bool),
    /// Number value (signed integer).
    NumberInteger(i64),
    /// Number value (unsigned integer).
    NumberUnsigned(u64),
    /// Number value (floating-point).
    NumberFloat(f64),
    /// String value.
    String(Vec<u8>),
    /// Array (ordered collection of values).
    Array(Vec<Value>),
    /// Object (set of name/value pairs, ordered by name). The values are boxed because C++
    /// points to them while the object grows.
    Object(BTreeMap<Vec<u8>, Box<Value>>),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.into())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value.into())
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Self {
        Self::NumberUnsigned(value.into())
    }
}

impl Value {
    /// `basic_json::type_name()`: the type's name in the library's errors.
    const fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Boolean(_) => "boolean",
            Self::NumberInteger(_) | Self::NumberUnsigned(_) | Self::NumberFloat(_) => "number",
            Self::String(_) => "string",
            Self::Array(_) => "array",
            Self::Object(_) => "object",
        }
    }

    /// `operator[](key)` of a mutable value: the member, which is made if it is absent. A null
    /// value becomes an object; any other type has no members.
    pub(crate) fn member(&mut self, key: &[u8]) -> Option<&mut Self> {
        if matches!(self, Self::Null) {
            *self = Self::Object(BTreeMap::new());
        }
        match self {
            Self::Object(members) => Some(members.entry(key.to_vec()).or_default()),
            _ => None,
        }
    }

    /// `operator[](key)` of a constant value: the member. Any value but an object has none, for
    /// which the library throws an exception that no caller catches. It asserts that an object
    /// has the member; where the build asserts nothing, this is a null value.
    pub(crate) fn at(&self, key: &str) -> &Self {
        const NULL: &Value = &Value::Null;
        let Self::Object(members) = self else {
            terminate(&format!(
                "[json.exception.type_error.305] cannot use operator[] with a string argument with {}",
                self.type_name()
            ));
        };
        let member = members.get(key.as_bytes());
        native_assert!(member.is_some());
        member.map_or(NULL, |member| member)
    }

    /// `get<std::string>()`: the string's bytes. The library throws an exception for any other
    /// type, which no caller catches.
    pub(crate) fn string(&self) -> &[u8] {
        let Self::String(string) = self else {
            terminate(&format!(
                "[json.exception.type_error.302] type must be string, but is {}",
                self.type_name()
            ));
        };
        string
    }

    /// `is_null()`.
    pub(crate) const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// The values that a loop over this one visits: an array's elements, an object's members by
    /// key, none for null, and the value itself for a scalar.
    pub(crate) fn iter(&self) -> Box<dyn Iterator<Item = &Self> + '_> {
        match self {
            Self::Null => Box::new(std::iter::empty()),
            Self::Array(elements) => Box::new(elements.iter()),
            Self::Object(members) => Box::new(members.values().map(|member| &**member)),
            _ => Box::new(std::iter::once(self)),
        }
    }

    /// Assign to a member of a value that is null or an object.
    pub(crate) fn set(&mut self, key: &str, value: Self) {
        if let Some(member) = self.member(key.as_bytes()) {
            *member = value;
        }
    }

    /// `push_back(value)`: a null value becomes an array; any other type takes no elements.
    pub(crate) fn push_back(&mut self, value: Self) -> Option<&mut Self> {
        if matches!(self, Self::Null) {
            *self = Self::Array(Vec::new());
        }
        match self {
            Self::Array(elements) => {
                elements.push(value);
                elements.last_mut()
            }
            _ => None,
        }
    }

    /// `dump(indent)`: the value's text, on one line when `indent` is negative. As in the
    /// library this recurses, once per level of nesting.
    pub(crate) fn dump(&self, indent: i32) -> Result<Vec<u8>, DumpError> {
        let mut out = Vec::new();
        self.write(&mut out, usize::try_from(indent).ok(), 0)?;
        Ok(out)
    }

    /// `serializer::dump`. `step` is the indentation of one level, `current` that of this one.
    fn write(
        &self,
        out: &mut Vec<u8>,
        step: Option<usize>,
        current: usize,
    ) -> Result<(), DumpError> {
        match self {
            Self::Null => out.extend_from_slice(b"null"),
            Self::Boolean(true) => out.extend_from_slice(b"true"),
            Self::Boolean(false) => out.extend_from_slice(b"false"),
            Self::NumberInteger(value) => out.extend_from_slice(value.to_string().as_bytes()),
            Self::NumberUnsigned(value) => out.extend_from_slice(value.to_string().as_bytes()),
            Self::NumberFloat(value) => dtoa::dump_float(out, *value),
            Self::String(value) => dump_escaped(out, value)?,
            Self::Array(elements) if elements.is_empty() => out.extend_from_slice(b"[]"),
            Self::Object(members) if members.is_empty() => out.extend_from_slice(b"{}"),
            Self::Array(elements) => {
                let inner = current + step.unwrap_or(0);
                for (index, element) in elements.iter().enumerate() {
                    out.push(if index == 0 { b'[' } else { b',' });
                    new_line(out, step, inner);
                    element.write(out, step, inner)?;
                }
                new_line(out, step, current);
                out.push(b']');
            }
            Self::Object(members) => {
                let inner = current + step.unwrap_or(0);
                for (index, (key, member)) in members.iter().enumerate() {
                    out.push(if index == 0 { b'{' } else { b',' });
                    new_line(out, step, inner);
                    dump_escaped(out, key)?;
                    out.extend_from_slice(if step.is_some() { b": " } else { b":" });
                    member.write(out, step, inner)?;
                }
                new_line(out, step, current);
                out.push(b'}');
            }
        }
        Ok(())
    }

    /// Move the values this one holds to `values`.
    fn take_children(&mut self, values: &mut Vec<Self>) {
        match self {
            Self::Array(elements) => values.append(elements),
            Self::Object(members) => {
                values.extend(std::mem::take(members).into_values().map(|member| *member));
            }
            _ => {}
        }
    }
}

/// `json_value::destroy`: values are taken out of their parents before these go, because a
/// deeply nested value would overflow the stack otherwise.
impl Drop for Value {
    fn drop(&mut self) {
        let mut values = Vec::new();
        self.take_children(&mut values);
        while let Some(mut value) = values.pop() {
            value.take_children(&mut values);
        }
    }
}

/// End the line and indent the next one, when the text has lines.
fn new_line(out: &mut Vec<u8>, step: Option<usize>, indent: usize) {
    if step.is_some() {
        out.push(b'\n');
        out.resize(out.len() + indent, b' ');
    }
}

/// Why a value has no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DumpError {
    /// The byte at an index of a string cannot be there in UTF-8.
    InvalidUtf8 {
        /// The byte's index.
        index: usize,
        /// The byte.
        byte: u8,
    },
    /// A string ends inside a UTF-8 sequence.
    IncompleteUtf8 {
        /// The string's last byte.
        last: u8,
    },
}

/// `type_error::what()`.
impl fmt::Display for DumpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 { index, byte } => write!(
                f,
                "[json.exception.type_error.316] invalid UTF-8 byte at index {index}: 0x{byte:02X}"
            ),
            Self::IncompleteUtf8 { last } => write!(
                f,
                "[json.exception.type_error.316] incomplete UTF-8 string; last byte: 0x{last:02X}"
            ),
        }
    }
}

/// `serializer::dump_escaped`, with the quotes its callers add: only what JSON requires is
/// escaped.
fn dump_escaped(out: &mut Vec<u8>, value: &[u8]) -> Result<(), DumpError> {
    if let Err(error) = std::str::from_utf8(value) {
        let start = error.valid_up_to();
        return Err(match error.error_len() {
            None => DumpError::IncompleteUtf8 {
                last: value[value.len() - 1],
            },
            Some(length) => {
                // The library names the byte its decoder stops at: a byte that starts no
                // sequence, or else the first that does not continue one.
                let index = if matches!(value[start], 0xC2..=0xF4) {
                    start + length
                } else {
                    start
                };
                DumpError::InvalidUtf8 {
                    index,
                    byte: value[index],
                }
            }
        });
    }
    out.push(b'"');
    for &byte in value {
        match byte {
            0x08 => out.extend_from_slice(b"\\b"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            0x0C => out.extend_from_slice(b"\\f"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0x00..=0x1F => out.extend_from_slice(format!("\\u{byte:04x}").as_bytes()),
            _ => out.push(byte),
        }
    }
    out.push(b'"');
    Ok(())
}

/// `lexer::token_type`, with the scanned value.
enum Token {
    /// A literal, a string or a number.
    Value(Value),
    BeginArray,
    BeginObject,
    EndArray,
    EndObject,
    NameSeparator,
    ValueSeparator,
    EndOfInput,
}

/// A container whose end the parser has not reached.
enum Open {
    Array(Vec<Value>),
    /// The members so far, and the key of the one being parsed.
    Object(BTreeMap<Vec<u8>, Box<Value>>, Vec<u8>),
}

/// `nlohmann::json::parse(text)`: the value of a text, or `None` where the library throws or,
/// told not to throw, returns a discarded value.
pub(crate) fn parse(text: &[u8]) -> Option<Value> {
    let mut lexer = Lexer { text, position: 0 };
    lexer.skip_bom()?;
    let value = lexer.parse_value()?;
    matches!(lexer.scan()?, Token::EndOfInput).then_some(value)
}

/// `detail::lexer` and `detail::parser`. Its functions return `None` for a parse error.
struct Lexer<'a> {
    text: &'a [u8],
    position: usize,
}

impl Lexer<'_> {
    /// `lexer::get`: the next byte, or `None` at the end of the input.
    fn get(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.position += 1;
        Some(byte)
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.position).copied()
    }

    /// `lexer::skip_bom`: a text may start with a whole UTF-8 byte order mark.
    fn skip_bom(&mut self) -> Option<()> {
        if self.peek() == Some(0xEF) {
            self.text.starts_with(b"\xEF\xBB\xBF").then_some(())?;
            self.position = 3;
        }
        Some(())
    }

    /// `parser::sax_parse_internal` with `json_sax_dom_parser`: one value. Open containers are
    /// on a stack of their own, so that nesting has no limit.
    fn parse_value(&mut self) -> Option<Value> {
        let mut open = Vec::new();
        let mut token = self.scan()?;
        loop {
            let mut value = match token {
                Token::Value(value) => value,
                Token::BeginArray => {
                    token = self.scan()?;
                    if !matches!(token, Token::EndArray) {
                        open.push(Open::Array(Vec::new()));
                        continue;
                    }
                    Value::Array(Vec::new())
                }
                Token::BeginObject => {
                    token = self.scan()?;
                    if !matches!(token, Token::EndObject) {
                        open.push(Open::Object(BTreeMap::new(), self.key(token)?));
                        token = self.scan()?;
                        continue;
                    }
                    Value::Object(BTreeMap::new())
                }
                _ => return None,
            };
            // Put the value into its container, and that into its own if it ends here.
            token = loop {
                match open.pop() {
                    None => return Some(value),
                    Some(Open::Array(mut elements)) => {
                        elements.push(value);
                        match self.scan()? {
                            Token::ValueSeparator => {
                                open.push(Open::Array(elements));
                                break self.scan()?;
                            }
                            Token::EndArray => value = Value::Array(elements),
                            _ => return None,
                        }
                    }
                    Some(Open::Object(mut members, key)) => {
                        // Of members with the same key, the last one stays.
                        members.insert(key, Box::new(value));
                        match self.scan()? {
                            Token::ValueSeparator => {
                                let token = self.scan()?;
                                open.push(Open::Object(members, self.key(token)?));
                                break self.scan()?;
                            }
                            Token::EndObject => value = Value::Object(members),
                            _ => return None,
                        }
                    }
                }
            };
        }
    }

    /// The key that `token` is, up to and with the separator after it.
    fn key(&mut self, token: Token) -> Option<Vec<u8>> {
        let Token::Value(mut key) = token else {
            return None;
        };
        let Value::String(key) = &mut key else {
            return None;
        };
        matches!(self.scan()?, Token::NameSeparator).then(|| std::mem::take(key))
    }

    /// `lexer::scan`: the next token.
    fn scan(&mut self) -> Option<Token> {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
        Some(match self.peek() {
            // The library ends the input at a NUL too, whatever follows it.
            None | Some(0) => Token::EndOfInput,
            Some(b'-' | b'0'..=b'9') => Token::Value(self.scan_number()?),
            Some(b't') => self.scan_literal(b"true", Value::Boolean(true))?,
            Some(b'f') => self.scan_literal(b"false", Value::Boolean(false))?,
            Some(b'n') => self.scan_literal(b"null", Value::Null)?,
            Some(byte) => {
                self.position += 1;
                match byte {
                    b'[' => Token::BeginArray,
                    b']' => Token::EndArray,
                    b'{' => Token::BeginObject,
                    b'}' => Token::EndObject,
                    b':' => Token::NameSeparator,
                    b',' => Token::ValueSeparator,
                    b'"' => Token::Value(Value::String(self.scan_string()?)),
                    _ => return None,
                }
            }
        })
    }

    fn scan_literal(&mut self, literal: &[u8], value: Value) -> Option<Token> {
        self.text[self.position..].starts_with(literal).then(|| {
            self.position += literal.len();
            Token::Value(value)
        })
    }

    /// `lexer::scan_string`, after the opening quote.
    fn scan_string(&mut self) -> Option<Vec<u8>> {
        let mut string = Vec::new();
        let start = self.position;
        loop {
            match self.get()? {
                b'"' => break,
                // Control characters must be escaped.
                0x00..=0x1F => return None,
                b'\\' => match self.get()? {
                    byte @ (b'"' | b'\\' | b'/') => string.push(byte),
                    b'b' => string.push(0x08),
                    b'f' => string.push(0x0C),
                    b'n' => string.push(b'\n'),
                    b'r' => string.push(b'\r'),
                    b't' => string.push(b'\t'),
                    b'u' => {
                        let character = self.scan_escaped_character()?;
                        string.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                    }
                    _ => return None,
                },
                byte => string.push(byte),
            }
        }
        // The library checks each sequence as it reads it; the outcome is the same.
        std::str::from_utf8(&self.text[start..self.position]).ok()?;
        Some(string)
    }

    /// The character of `\u`, with that of the second `\u` of a surrogate pair.
    fn scan_escaped_character(&mut self) -> Option<char> {
        let first = self.get_codepoint()?;
        if !(0xD800..=0xDBFF).contains(&first) {
            // A low surrogate cannot stand alone, and is no character.
            return char::from_u32(first);
        }
        if self.get()? != b'\\' || self.get()? != b'u' {
            return None;
        }
        let second = self.get_codepoint()?;
        if !(0xDC00..=0xDFFF).contains(&second) {
            return None;
        }
        char::from_u32(0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00))
    }

    /// `lexer::get_codepoint`: four hexadecimal digits.
    fn get_codepoint(&mut self) -> Option<u32> {
        (0..4).try_fold(0, |codepoint, _| {
            Some(codepoint * 16 + char::from(self.get()?).to_digit(16)?)
        })
    }

    /// `lexer::scan_number`: an integer that fits neither 64-bit type becomes a
    /// floating-point number, and one too large for that is an error.
    fn scan_number(&mut self) -> Option<Value> {
        let start = self.position;
        let negative = self.peek() == Some(b'-');
        if negative {
            self.position += 1;
        }
        // No digit follows a leading zero: it would be a token of its own.
        if self.peek() == Some(b'0') {
            self.position += 1;
        } else {
            self.scan_digits()?;
        }
        let mut integer = true;
        if self.peek() == Some(b'.') {
            integer = false;
            self.position += 1;
            self.scan_digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            integer = false;
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            self.scan_digits()?;
        }
        let number = std::str::from_utf8(&self.text[start..self.position]).ok()?;
        if integer && negative {
            if let Ok(value) = number.parse() {
                return Some(Value::NumberInteger(value));
            }
        } else if integer && let Ok(value) = number.parse() {
            return Some(Value::NumberUnsigned(value));
        }
        let value: f64 = number.parse().ok()?;
        value.is_finite().then_some(Value::NumberFloat(value))
    }

    /// At least one decimal digit.
    fn scan_digits(&mut self) -> Option<()> {
        let start = self.position;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
        (self.position != start).then_some(())
    }
}

/// A pointer to the value for C++, or null.
fn pointer(value: Option<&mut Value>) -> *mut Value {
    value.map_or(std::ptr::null_mut(), std::ptr::from_mut)
}

/// A null value for C++ to own.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_json_create() -> *mut Value {
    Box::into_raw(Box::default())
}

/// Destroy a value that [`openttd_rust_json_create`] made.
///
/// # Safety
/// The module's contract; this ends the root's life.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export that takes back its root")]
pub unsafe extern "C" fn openttd_rust_json_destroy(root: *mut Value) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(root) });
}

/// `operator[](key)` of a mutable value: the member, made if it is absent, or null when the
/// value is neither null nor an object.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_member(value: *mut Value, key: ByteSpan) -> *mut Value {
    // SAFETY: The module's contract.
    pointer(unsafe { (*value).member(key.bytes()) })
}

/// `operator[](key)` of a constant value: the member, or null when there is none.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_find(
    value: *const Value,
    key: ByteSpan,
) -> *const Value {
    // SAFETY: The module's contract.
    match unsafe { &*value } {
        // SAFETY: The module's contract.
        Value::Object(members) => members
            .get(unsafe { key.bytes() })
            .map_or(std::ptr::null(), |member| &raw const **member),
        _ => std::ptr::null(),
    }
}

/// `push_back` of a null value: the new element, or null when the value is neither null nor an
/// array.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_append(value: *mut Value) -> *mut Value {
    // SAFETY: The module's contract.
    pointer(unsafe { (*value).push_back(Value::Null) })
}

/// `size()` of what a loop over the value visits: an array's elements, nothing for null, and
/// the value itself for a scalar. No caller loops over an object.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_size(value: *const Value) -> usize {
    // SAFETY: The module's contract.
    match unsafe { &*value } {
        Value::Null => 0,
        Value::Array(elements) => elements.len(),
        _ => 1,
    }
}

/// The value at an index below [`openttd_rust_json_size`].
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_element(
    value: *const Value,
    index: usize,
) -> *const Value {
    // SAFETY: The module's contract.
    match unsafe { &*value } {
        Value::Array(elements) => elements
            .get(index)
            .map_or(std::ptr::null(), std::ptr::from_ref),
        _ => value,
    }
}

/// Assign `nlohmann::json::array()`.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_set_array(value: *mut Value) {
    // SAFETY: The module's contract.
    unsafe { *value = Value::Array(Vec::new()) };
}

/// Assign a boolean.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_set_boolean(value: *mut Value, boolean: bool) {
    // SAFETY: The module's contract.
    unsafe { *value = Value::Boolean(boolean) };
}

/// Assign a signed integer.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_set_integer(value: *mut Value, integer: i64) {
    // SAFETY: The module's contract.
    unsafe { *value = Value::NumberInteger(integer) };
}

/// Assign an unsigned integer.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_set_unsigned(value: *mut Value, integer: u64) {
    // SAFETY: The module's contract.
    unsafe { *value = Value::NumberUnsigned(integer) };
}

/// Assign a string.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_set_string(value: *mut Value, string: ByteSpan) {
    // SAFETY: The module's contract.
    unsafe { *value = Value::String(string.bytes().to_vec()) };
}

/// `get<std::string>()`: the string's bytes until the value changes, or a null span for any
/// other type.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_string(value: *const Value) -> ByteSpan {
    // SAFETY: The module's contract.
    match unsafe { &*value } {
        Value::String(string) => ByteSpan::of(string),
        _ => ByteSpan::EMPTY,
    }
}

/// `type_name()`, in static storage.
///
/// # Safety
/// The module's contract.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_type_name(value: *const Value) -> ByteSpan {
    // SAFETY: The module's contract.
    ByteSpan::of(unsafe { &*value }.type_name().as_bytes())
}

/// `dump(indent)`: 1 with the text written to `sink`, or 0 with the message of the exception
/// that the caller throws.
///
/// # Safety
/// The module's contract; `sink` appends to `target` during the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over a live value")]
pub unsafe extern "C" fn openttd_rust_json_dump(
    value: *const Value,
    indent: i32,
    sink: Sink,
    target: *mut c_void,
) -> u8 {
    // SAFETY: The module's contract.
    write_dump(unsafe { &*value }, indent, sink, target)
}

/// [`Value::dump`] into a native string: its text and 1, or its error's message and 0.
pub(crate) fn write_dump(value: &Value, indent: i32, sink: Sink, target: *mut c_void) -> u8 {
    match value.dump(indent) {
        Ok(text) => {
            sink(target, text.as_ptr(), text.len());
            1
        }
        Err(error) => {
            let message = error.to_string();
            sink(target, message.as_ptr(), message.len());
            0
        }
    }
}

#[cfg(test)]
mod tests;
