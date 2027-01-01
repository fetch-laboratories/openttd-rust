/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Encoded-string compatibility and serialization; results own all returned storage.
//!
//! The result-owner contract of the exports: `openttd_rust_encoded_serialize`, `_legacy`,
//! `_negatives` and `_replace` each allocate a result that the caller owns and destroys once
//! with `openttd_rust_encoded_destroy`, never with C++ `delete` or `free`, and with no other
//! access in progress. A view's bytes are borrowed from the result and stay valid until that
//! destroy; a view of empty output has a null pointer. A diagnostic's offsets refer to the
//! input the result was made from.

use crate::consumer::SeparatorUsage;
use crate::control_codes::{
    SCC_ENCODED, SCC_ENCODED_INTERNAL, SCC_ENCODED_NUMERIC, SCC_ENCODED_STRING,
    SCC_RECORD_SEPARATOR,
};
use crate::debug::{Bytes, debug};
use crate::strings_type::{EncodedBytes, StringID, StringParameterData};
use crate::{builder, consumer, integer, utf8};

// Existing native result protocol, unwrapped only by `view`.
const ASSERTION_NUMERIC_REMAINDER: u8 = 1;
const ASSERTION_ENCODED_PREFIX: u8 = 2;

/// Tagged scalar/borrowed-byte descriptor; never a C++ variant layout.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Descriptor {
    /// Numeric bits, used only for tag 1.
    pub value: u64,
    /// Borrowed string bytes, used only for tag 2.
    pub bytes: *const u8,
    /// Borrowed byte length, used only for tag 2.
    pub length: usize,
    /// `StringParameter::type`: the control code to interpret this data with when it's the first
    /// parameter, otherwise 0. Encoding does not read it.
    pub r#type: u32,
    /// 0 empty, 1 unsigned integer, 2 arbitrary string bytes.
    pub kind: u8,
}

/// Immutable result view, valid only while its opaque Rust owner lives.
#[repr(C)]
pub struct View {
    /// Rust-owned output; empty output returns null.
    pub bytes: *const u8,
    /// Output byte length.
    pub length: usize,
    /// Number of ordered integer diagnostics.
    pub diagnostic_count: usize,
    /// Original-input remainder offset for assertion kind 1.
    pub assertion_offset: usize,
    /// Remainder length for kind 1, decoded first-character length for kind 2.
    pub assertion_length: usize,
    /// Forbidden string's first codepoint for assertion kind 2.
    pub assertion_codepoint: u32,
    /// One when compatibility output replaces the original string, zero for unchanged.
    pub apply: u8,
    /// 0 none, 1 numeric record remainder, 2 forbidden string prefix.
    pub assertion_kind: u8,
}

/// Byte spans are offsets in the operation's complete borrowed encoded input.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Diagnostic {
    /// First byte of the original integer error substring.
    pub offset: usize,
    /// Length of that substring.
    pub length: usize,
    /// Following preview length (up to four), bounded by the original record/input.
    pub tail_length: usize,
    /// Original integer error classification 1 invalid, 2 range, 3 negative hex.
    pub kind: u8,
}

impl Diagnostic {
    /// `StringConsumer::LogError` of this error in `input`, the operation's whole input.
    pub(super) fn log(&self, input: &[u8]) {
        let (part, rest) = input[self.offset..].split_at(self.length);
        if self.kind == integer::INTEGER_NEGATIVE_HEX_OUT_OF_RANGE {
            debug!(misc, 0, "Integer out of range: '{}'", Bytes(part));
        } else {
            debug!(
                misc,
                0,
                "{}: '{}'+'{}'",
                if self.kind == integer::INTEGER_OUT_OF_RANGE {
                    "Integer out of range"
                } else {
                    "Cannot parse integer"
                },
                Bytes(part),
                Bytes(&rest[..self.tail_length])
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Output {
    bytes: EncodedBytes,
    diagnostics: Vec<Diagnostic>,
    apply: bool,
    assertion_kind: u8,
    assertion_offset: usize,
    assertion_length: usize,
    assertion_codepoint: u32,
}

impl Output {
    pub(super) fn view(&self) -> View {
        View {
            bytes: if self.bytes.as_slice().is_empty() {
                std::ptr::null()
            } else {
                self.bytes.as_slice().as_ptr()
            },
            length: self.bytes.as_slice().len(),
            diagnostic_count: self.diagnostics.len(),
            assertion_offset: self.assertion_offset,
            assertion_length: self.assertion_length,
            assertion_codepoint: self.assertion_codepoint,
            apply: u8::from(self.apply),
            assertion_kind: self.assertion_kind,
        }
    }

    /// The output bytes.
    pub(super) fn into_bytes(self) -> EncodedBytes {
        self.bytes
    }

    pub(super) fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub(super) fn diagnostic(&self, index: usize) -> Diagnostic {
        self.diagnostics[index]
    }

    fn append(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn character(&mut self, codepoint: u32) {
        let encoded = utf8::encode(codepoint);
        self.append(&encoded.bytes[..encoded.length]);
    }

    fn number(&mut self, value: u64) {
        let encoded = builder::integer(value, false, 16);
        self.append(&encoded.bytes[..encoded.length]);
    }

    fn error(&mut self, result: &integer::IntegerResult, base: usize, available: usize) {
        self.diagnostics.push(Diagnostic {
            offset: base + result.error_offset,
            length: result.error_length,
            tail_length: if result.error_kind == integer::INTEGER_NEGATIVE_HEX_OUT_OF_RANGE {
                0
            } else {
                (available - result.error_offset - result.error_length).min(4)
            },
            kind: result.error_kind,
        });
    }

    fn get_encoded_string_with_args<'t>(
        &mut self,
        id: StringID,
        parameters: impl IntoIterator<Item = StringParameterData<'t>>,
        assertions: bool,
    ) {
        self.character(SCC_ENCODED_INTERNAL);
        self.number(u64::from(id.base()));
        for parameter in parameters {
            self.character(SCC_RECORD_SEPARATOR);
            match parameter {
                StringParameterData::Empty => {}
                StringParameterData::Integer(value) => {
                    self.character(SCC_ENCODED_NUMERIC);
                    self.number(value);
                }
                StringParameterData::String(bytes) => {
                    if assertions {
                        // The facade supplies the native WITH_ASSERT policy.
                        /* Don't allow an encoded string to contain another encoded string. */
                        let first = utf8::decode(bytes);
                        if first.length > 0
                            && matches!(
                                first.codepoint,
                                SCC_ENCODED | SCC_ENCODED_INTERNAL | SCC_RECORD_SEPARATOR
                            )
                        {
                            self.assertion_kind = ASSERTION_ENCODED_PREFIX;
                            self.assertion_length = first.length;
                            self.assertion_codepoint = first.codepoint;
                            return;
                        }
                    }
                    self.character(SCC_ENCODED_STRING);
                    self.append(bytes);
                }
            }
        }
    }
}

/// `GetEncodedStringWithArgs`: encode a string with its parameters, so it can
/// be stored and decoded later without storing parameters separately.
pub(super) fn get_encoded_string_with_args<'t>(
    id: StringID,
    parameters: impl IntoIterator<Item = StringParameterData<'t>>,
    assertions: bool,
) -> Output {
    let mut result = Output {
        apply: true,
        ..Output::default()
    };
    result.get_encoded_string_with_args(id, parameters, assertions);
    result
}

/// `FixSCCEncoded`: fix old encoded markers before string validation runs.
/// Bail out on invalid input rather than continuing token replacement.
pub(super) fn fix_scc_encoded(src: &[u8], fix_code: bool) -> Output {
    if src.is_empty() {
        return Output::default();
    }
    /* Convert old escape-style encoding to record separator encoding.
     * Initial <SCC_ENCODED><STRINGID> stays the same.
     * :<SCC_ENCODED><STRINGID> becomes <RS><SCC_ENCODED><STRINGID>.
     * :<HEX> becomes <RS><SCC_ENCODED_NUMERIC><HEX>.
     * :"<STRING>" becomes <RS><SCC_ENCODED_STRING><STRING>.
     */
    let mut result = Output {
        apply: true,
        ..Output::default()
    };
    let mut position = 0;
    // Presence of SCC_ENCODED determines whether this is an encoded string.
    let mut is_encoded = false;
    // Inside a string between double quotes.
    let mut in_string = false;
    // A parameter type needs to be emitted.
    let mut need_type = true;
    while position < src.len() {
        let decoded = utf8::decode(&src[position..]);
        if decoded.length == 0 {
            break;
        }
        position += decoded.length;
        let character = decoded.codepoint;
        if character == SCC_ENCODED || (fix_code && matches!(character, 0xe028 | 0xe02a)) {
            result.character(SCC_ENCODED);
            need_type = false;
            is_encoded = true;
            continue;
        }
        /* If the first character is not SCC_ENCODED then no conversion is needed. */
        if !is_encoded {
            return Output::default();
        }
        if character == u32::from(b'"') {
            in_string = !in_string;
            if in_string && need_type {
                /* Started a new string parameter. */
                result.character(SCC_ENCODED_STRING);
                need_type = false;
            }
            continue;
        }
        if !in_string && character == u32::from(b':') {
            result.character(SCC_RECORD_SEPARATOR);
            need_type = true;
            continue;
        }
        if need_type {
            /* Started a new numeric parameter. */
            result.character(SCC_ENCODED_NUMERIC);
            need_type = false;
        }
        result.character(character);
    }
    result
}

/// `FixSCCEncodedNegative`: reencode negative numeric records as `uint64_t`.
pub(super) fn fix_scc_encoded_negative(src: &[u8]) -> Output {
    /* Check whether this is an encoded string. */
    let mut position = consumer::read_utf8_if(src, SCC_ENCODED);
    if position == 0 {
        return Output::default();
    }
    let mut result = Output {
        apply: true,
        ..Output::default()
    };
    result.character(SCC_ENCODED);
    let separator = utf8::encode(SCC_RECORD_SEPARATOR);
    while position < src.len() {
        /* Copy until next record. */
        let copied = consumer::until(
            &src[position..],
            &separator.bytes[..separator.length],
            SeparatorUsage::READ_ONE_SEPARATOR,
        );
        result.append(&src[position..position + copied.result_length]);
        position += copied.consumed_length;
        /* Check whether this is a numeric parameter. */
        let length = consumer::read_utf8_if(&src[position..], SCC_ENCODED_NUMERIC);
        if length == 0 {
            continue;
        }
        position += length;
        result.character(SCC_ENCODED_NUMERIC);
        /* First try unsigned. */
        let unsigned = integer::parse(&src[position..], 16, 64, false, false);
        let value = if unsigned.length > 0 {
            unsigned.value_bits
        } else {
            /* Read as signed, store as unsigned. */
            let signed = integer::parse(&src[position..], 16, 64, true, false);
            if signed.error_kind != 0 {
                result.error(&signed, position, src.len() - position);
            }
            signed.value_bits // Failure is the original default zero.
        };
        position += integer::skip(&src[position..], 16);
        result.number(value);
    }
    result
}

/// `EncodedString::ReplaceParam`: return an empty result if decoding fails.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the value of a 32-bit parse, as the original's StringID"
)]
pub(super) fn replace_param<'a>(
    src: &'a [u8],
    index: usize,
    replacement: StringParameterData<'a>,
    numeric_assertions: bool,
    string_assertions: bool,
) -> Output {
    let mut result = Output {
        apply: true,
        ..Output::default()
    };
    let mut position = consumer::read_utf8_if(src, SCC_ENCODED_INTERNAL);
    if position == 0 {
        return result;
    }
    let id = integer::parse(&src[position..], 16, 32, false, false);
    if id.length == 0 {
        return result;
    }
    position += integer::skip(&src[position..], 16);
    if position < src.len() {
        let length = consumer::read_utf8_if(&src[position..], SCC_RECORD_SEPARATOR);
        if length == 0 {
            return result;
        }
        position += length;
    }
    let separator = utf8::encode(SCC_RECORD_SEPARATOR);
    let mut parameters = Vec::new();
    while position < src.len() {
        let lengths = consumer::until(
            &src[position..],
            &separator.bytes[..separator.length],
            SeparatorUsage::SKIP_ONE_SEPARATOR,
        );
        let start = position;
        let record = &src[start..start + lengths.result_length];
        position += lengths.consumed_length;
        if record.is_empty() {
            /* This is an empty parameter. */
            parameters.push(StringParameterData::Empty);
            continue;
        }
        /* Get the parameter type. */
        let parameter_type = utf8::decode(record);
        let consumed = if parameter_type.length == 0 {
            1
        } else {
            parameter_type.length
        };
        let payload = &record[consumed..];
        let parameter = match parameter_type.codepoint {
            SCC_ENCODED_NUMERIC if parameter_type.length > 0 => {
                let parsed = integer::parse(payload, 16, 64, false, false);
                if parsed.error_kind != 0 {
                    result.error(&parsed, start + consumed, payload.len());
                }
                let skipped = integer::skip(payload, 16);
                if numeric_assertions && skipped < payload.len() {
                    result.assertion_kind = ASSERTION_NUMERIC_REMAINDER;
                    result.assertion_offset = start + consumed + skipped;
                    result.assertion_length = payload.len() - skipped;
                    return result;
                }
                StringParameterData::Integer(parsed.value_bits)
            }
            SCC_ENCODED_STRING if parameter_type.length > 0 => StringParameterData::String(payload),
            // Unknown parameter, make it blank.
            _ => StringParameterData::Empty,
        };
        parameters.push(parameter);
    }
    if index >= parameters.len() {
        return result;
    }
    parameters[index] = replacement;
    let id = StringID::from_base(id.value_bits as u32);
    result.get_encoded_string_with_args(id, parameters, string_assertions);
    result
}

/// Translate an encoded-string assertion recorded in `result` into a native assertion failure,
/// shared by Rust serialization (`strings_func::encode`) and replacement
/// (`replace_param_encoded`).
pub(crate) fn assert_encoded_result(result: &Output) {
    let view = result.view();
    if view.assertion_kind == ASSERTION_NUMERIC_REMAINDER {
        crate::services_assert::native_assert!(view.assertion_length == 0);
    } else if view.assertion_kind == ASSERTION_ENCODED_PREFIX {
        let (len, c) = (view.assertion_length, view.assertion_codepoint);
        crate::services_assert::native_assert!(
            len == 0
                || (c != SCC_ENCODED && c != SCC_ENCODED_INTERNAL && c != SCC_RECORD_SEPARATOR)
        );
    }
}

/// `EncodedString::ReplaceParam`, for Rust callers: logs integer diagnostics, preserves the
/// native assertion policy, and returns the resulting encoded bytes (empty on decode failure).
pub(crate) fn replace_param_encoded(
    src: &[u8],
    index: usize,
    replacement: StringParameterData<'_>,
) -> EncodedBytes {
    let assert = crate::services_assert::asserting();
    let result = replace_param(src, index, replacement, assert, assert);
    for diagnostic in result.diagnostics() {
        diagnostic.log(src);
    }
    assert_encoded_result(&result);
    result.into_bytes()
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRustEncodedParameter" ["probe"] => Descriptor {
        value,
        bytes,
        length,
        r#type => type,
        kind,
    };
    "OpenTTDRustEncodedView" ["probe"] => View {
        bytes,
        length,
        diagnostic_count,
        assertion_offset,
        assertion_length,
        assertion_codepoint,
        apply,
        assertion_kind,
    };
    "OpenTTDRustEncodedDiagnostic" ["probe"] => Diagnostic {
        offset,
        length,
        tail_length,
        kind,
    };
}

/// One `StringParameter`'s data, borrowed for the enclosing export's call. The facade's
/// visitor writes tag 0 for `std::monostate`, 1 for `uint64_t` and 2 for `std::string`.
///
/// # Safety
/// The tag is 0, 1 or 2, and a tag-2 span meets [`utf8::borrow`]'s byte-span contract and
/// stays valid for the returned borrow `'a`.
#[allow(unsafe_code, reason = "borrows a descriptor's byte span")]
unsafe fn encoded_parameter<'a>(descriptor: &Descriptor) -> StringParameterData<'a> {
    match descriptor.kind {
        0 => StringParameterData::Empty,
        1 => StringParameterData::Integer(descriptor.value),
        // The facade writes 2 here.
        _ => StringParameterData::String(
            // SAFETY: The byte-span contract of this function.
            unsafe { utf8::borrow(descriptor.bytes, descriptor.length) },
        ),
    }
}

/// `GetEncodedStringWithArgs` for C++. `string_assertions` is the original's `WITH_ASSERT`
/// guard, 0 or 1.
///
/// # Safety
/// A nonzero `count` addresses `count` initialized descriptors in one live immutable
/// allocation of at most `isize::MAX` bytes, which may be under-aligned (`encoded_ffi.h`);
/// each has tag 0, 1 or 2, and each tag-2 span meets [`utf8::borrow`]'s byte-span contract
/// for the call. A zero count permits null.
/// The result is the module's result owner.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "an export that reads its descriptors and returns an owner"
)]
pub unsafe extern "C" fn openttd_rust_encoded_serialize(
    id: u32,
    descriptors: *const Descriptor,
    count: usize,
    string_assertions: u8,
) -> *mut std::ffi::c_void {
    let parameters = (0..count).map(|index| {
        // SAFETY: The descriptor contract of this function. MSVC i686 can under-align a
        // stack array, so no reference or slice is formed over the C++ storage: each
        // descriptor is copied out with an unaligned read.
        let descriptor = unsafe { descriptors.add(index).read_unaligned() };
        // SAFETY: The descriptor contract of this function.
        unsafe { encoded_parameter(&descriptor) }
    });
    Box::into_raw(Box::new(get_encoded_string_with_args(
        StringID::from_base(id),
        parameters,
        string_assertions != 0,
    )))
    .cast()
}

/// `FixSCCEncoded` for C++: the permissive legacy quote and colon conversion, without
/// validating numeric text. `fix_code` is 0 or 1.
///
/// # Safety
/// `data` and `length` meet [`utf8::borrow`]'s byte-span contract. The result is the module's
/// result owner.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "an export that borrows its byte span and returns an owner"
)]
pub unsafe extern "C" fn openttd_rust_encoded_legacy(
    data: *const u8,
    length: usize,
    fix_code: u8,
) -> *mut std::ffi::c_void {
    // SAFETY: The byte-span contract of this function.
    let bytes = unsafe { utf8::borrow(data, length) };
    Box::into_raw(Box::new(fix_scc_encoded(bytes, fix_code != 0))).cast()
}

/// `FixSCCEncodedNegative` for C++: numeric records tried as unsigned hex before signed, then
/// zero.
///
/// # Safety
/// `data` and `length` meet [`utf8::borrow`]'s byte-span contract. The result is the module's
/// result owner.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "an export that borrows its byte span and returns an owner"
)]
pub unsafe extern "C" fn openttd_rust_encoded_negatives(
    data: *const u8,
    length: usize,
) -> *mut std::ffi::c_void {
    // SAFETY: The byte-span contract of this function.
    let bytes = unsafe { utf8::borrow(data, length) };
    Box::into_raw(Box::new(fix_scc_encoded_negative(bytes))).cast()
}

/// `EncodedString::ReplaceParam` for C++. Numeric assertions are active when `!NDEBUG` or
/// `WITH_ASSERT`, string assertions under `WITH_ASSERT`; each flag is 0 or 1.
///
/// # Safety
/// `data` and `length` and the replacement's tag-2 span meet [`utf8::borrow`]'s byte-span
/// contract, and the replacement's tag is 0, 1 or 2. The result is the module's result owner.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "an export that borrows its byte spans and returns an owner"
)]
pub unsafe extern "C" fn openttd_rust_encoded_replace(
    data: *const u8,
    length: usize,
    index: usize,
    replacement: Descriptor,
    numeric_assertions: u8,
    string_assertions: u8,
) -> *mut std::ffi::c_void {
    // SAFETY: The byte-span contract of this function.
    let bytes = unsafe { utf8::borrow(data, length) };
    // SAFETY: The descriptor contract of this function.
    let replacement = unsafe { encoded_parameter(&replacement) };
    Box::into_raw(Box::new(replace_param(
        bytes,
        index,
        replacement,
        numeric_assertions != 0,
        string_assertions != 0,
    )))
    .cast()
}

/// The output view of a result, for C++.
///
/// # Safety
/// `owner` is a live result owner.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its result owner")]
pub unsafe extern "C" fn openttd_rust_encoded_view(owner: *const std::ffi::c_void) -> View {
    // SAFETY: The result-owner contract of this function.
    unsafe { &*owner.cast::<Output>() }.view()
}

/// One diagnostic of a result, for C++.
///
/// # Safety
/// `owner` is a live result owner and `index` is below its view's `diagnostic_count`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its result owner")]
pub unsafe extern "C" fn openttd_rust_encoded_diagnostic(
    owner: *const std::ffi::c_void,
    index: usize,
) -> Diagnostic {
    // SAFETY: The result-owner contract of this function.
    unsafe { &*owner.cast::<Output>() }.diagnostic(index)
}

/// Destroy a result, for C++; null does nothing.
///
/// # Safety
/// A nonnull `owner` is a live result owner, destroyed once.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that takes back its result owner")]
pub unsafe extern "C" fn openttd_rust_encoded_destroy(owner: *mut std::ffi::c_void) {
    if !owner.is_null() {
        // SAFETY: The result-owner contract of this function.
        drop(unsafe { Box::from_raw(owner.cast::<Output>()) });
    }
}

/// #736: original `encoded-comparison.cpp` observations, frozen from the unchanged original
/// (`encoded/comparison-oracle.txt`) and replayed on the Rust operations. The C++ adapter
/// steps (`src/rust/encoded_adapter.hpp` and the candidate `strings.cpp`/`saveload.cpp`
/// facades) are reconstructed where they turn Rust results into logs, assertions and strings.
#[cfg(test)]
mod tests {
    use super::{
        Output, StringID, StringParameterData, fix_scc_encoded, fix_scc_encoded_negative,
        get_encoded_string_with_args, replace_param,
    };
    use crate::oracle;
    use std::collections::HashSet;
    use std::fmt::Write as _;

    const ORACLE: &str = include_str!("encoded/comparison-oracle.txt");
    const NUMERIC_ASSERTION: &str = "!record.AnyBytesLeft()";
    const STRING_ASSERTION: &str =
        "len == 0 || (c != SCC_ENCODED && c != SCC_ENCODED_INTERNAL && c != SCC_RECORD_SEPARATOR)";

    fn utf8(codepoint: u32) -> Vec<u8> {
        char::from_u32(codepoint).unwrap().to_string().into_bytes()
    }

    fn hex(bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return "-".into();
        }
        bytes.iter().fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
    }

    fn unhex(text: &str) -> Vec<u8> {
        if text == "-" {
            return Vec::new();
        }
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    /// The driver's `token`: E, N<hex>, or S<hex> ("S-" when empty).
    #[derive(Clone)]
    enum Token {
        E,
        N(u64),
        S(Vec<u8>),
    }

    fn token(value: &Token) -> String {
        match value {
            Token::E => "E".into(),
            Token::N(value) => format!("N{value:x}"),
            Token::S(bytes) => format!("S{}", hex(bytes)),
        }
    }

    fn s(bytes: &[u8]) -> Token {
        Token::S(bytes.to_vec())
    }

    fn cat(parts: &[&[u8]]) -> Vec<u8> {
        parts.concat()
    }

    /// `tools/encoded-comparison.py` `corpus()`, deduplicated in first-appearance order.
    fn corpus() -> Vec<String> {
        let mut records = Vec::new();
        legacy_records(&mut records);
        negative_records(&mut records);
        replace_records(&mut records);
        public_records(&mut records);
        let mut seen = HashSet::new();
        records.retain(|record| seen.insert(record.clone()));
        records
    }

    /// Legacy quote/colon conversions, without and with code fixing.
    fn legacy_records(records: &mut Vec<String>) {
        let encoded = utf8(0xe000);
        let e = encoded.as_slice();
        let mut legacy_values: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"text".to_vec(),
            b"\xff".to_vec(),
            cat(&[b"\xff", e]),
            cat(&[b"\xf0\x9f\x98\x80", e]),
            e.to_vec(),
            cat(&[e, b"0"]),
            cat(&[e, b"0\xffignored"]),
            cat(&[e, b"0:\xffignored"]),
            cat(&[e, b"0:\"x:y\""]),
            cat(&[e, b"0:\"unmatched"]),
            cat(&[e, b"0:\"", e, b"12:q\""]),
            cat(&[e, b"0:\"x\":"]),
            cat(&[e, b"0::1"]),
            cat(&[e, b"0:\x00:1"]),
            cat(&[e, b"0:\"x\"2"]),
            cat(&[e, b"0:\"x\"\"y\""]),
            cat(&[e, b"0:abc::\"\":-xyz"]),
        ];
        for marker in [utf8(0xe028), utf8(0xe02a)] {
            let m = marker.as_slice();
            legacy_values.push(cat(&[m, b"1"]));
            legacy_values.push(cat(&[m, b"1:\"x:y\":", m, b"2"]));
            legacy_values.push(cat(&[e, b"0:\"", m, b":x\""]));
        }
        for fix in 0..2 {
            for value in &legacy_values {
                records.push(format!("legacy {fix} {}", hex(value)));
            }
        }
    }

    /// Negative numeric repair records.
    fn negative_records(records: &mut Vec<String>) {
        let (encoded, internal, numeric, string) =
            (utf8(0xe000), utf8(0xe001), utf8(0xe002), utf8(0xe003));
        let (e, i, n, st) = (
            encoded.as_slice(),
            internal.as_slice(),
            numeric.as_slice(),
            string.as_slice(),
        );
        let rs: &[u8] = b"\x1e";
        for value in [
            b"".to_vec(),
            b"text".to_vec(),
            b"\xff".to_vec(),
            cat(&[i, b"0"]),
            e.to_vec(),
            cat(&[e, b"000A"]),
        ] {
            records.push(format!("negative {}", hex(&value)));
        }
        let values: [&[u8]; 21] = [
            b"0",
            b"0000",
            b"AaFF",
            b"00ABC",
            b"-0",
            b"-1",
            b"-7fffffffffffffff",
            b"-8000000000000000",
            b"-8000000000000001",
            b"ffffffffffffffff",
            b"10000000000000000",
            b"FFFFFFFFFFFFFFFF",
            b"",
            b"-",
            b"+1",
            b"xyz",
            b"-xyz",
            b"0x2",
            b"deadTAIL",
            b"-deadTAIL",
            b"\xff\x00bad",
        ];
        let suffixes: [Vec<u8>; 3] = [b"".to_vec(), cat(&[rs, st, b"tail"]), b"!suffix".to_vec()];
        for value in values {
            for suffix in &suffixes {
                let record = cat(&[e, b"0", rs, n, value, suffix]);
                records.push(format!("negative {}", hex(&record)));
            }
        }
        let last = cat(&[e, b"0", rs, n, b"-xyz", rs, n, b"10000000000000000"]);
        records.push(format!("negative {}", hex(&last)));
    }

    /// Internal-record parameter replacement.
    fn replace_records(records: &mut Vec<String>) {
        let (encoded, internal, numeric, string) =
            (utf8(0xe000), utf8(0xe001), utf8(0xe002), utf8(0xe003));
        let (e, i, n, st) = (
            encoded.as_slice(),
            internal.as_slice(),
            numeric.as_slice(),
            string.as_slice(),
        );
        let rs: &[u8] = b"\x1e";
        let replacements = [
            Token::E,
            Token::N(42),
            Token::N(u64::MAX),
            s(b""),
            s(b"new"),
            s(b"a\x00b"),
            s(&cat(&[b"a", rs, b"x"])),
        ];
        let items: Vec<Vec<Vec<u8>>> = vec![
            vec![],
            vec![b"".to_vec()],
            vec![b"".to_vec(), b"".to_vec()],
            vec![b"".to_vec(), b"".to_vec(), b"".to_vec()],
            vec![b"unknown".to_vec(), st.to_vec()],
            vec![cat(&[st, b"old"]), b"".to_vec(), cat(&[n, b"2a"])],
            vec![cat(&[n, b"-1"]), cat(&[st, b"tail"])],
            vec![cat(&[n, b"10000000000000000"]), b"unknown".to_vec()],
            vec![b"\xffunknown".to_vec(), cat(&[st, b"last"])],
            vec![cat(&[n, b"2fTAIL"]), cat(&[st, b"last"])],
            vec![cat(&[n, b"-"]), cat(&[n, b"1x"]), cat(&[n, b"xyz"])],
        ];
        for record in &items {
            let mut src = cat(&[i, b"000A"]);
            if !record.is_empty() {
                src.extend_from_slice(rs);
                src.extend_from_slice(&record.join(rs));
            }
            for index in [0, 1, 2, 99] {
                for replacement in &replacements {
                    records.push(format!(
                        "replace {index} {} {}",
                        token(replacement),
                        hex(&src)
                    ));
                }
            }
        }
        for src in [
            b"".to_vec(),
            cat(&[e, b"0"]),
            b"plain".to_vec(),
            b"\xff".to_vec(),
            i.to_vec(),
            cat(&[i, b"-1"]),
            cat(&[i, b"100000000"]),
            cat(&[i, b"0x2"]),
            cat(&[i, b"0x"]),
            cat(&[i, b"f", rs, n, b"1"]),
        ] {
            records.push(format!("replace 0 N2a {}", hex(&src)));
        }
    }

    /// Public serialization, clearing, replacement and default records.
    fn public_records(records: &mut Vec<String>) {
        let (encoded, internal) = (utf8(0xe000), utf8(0xe001));
        let (e, i) = (encoded.as_slice(), internal.as_slice());
        let rs: &[u8] = b"\x1e";
        let parameter_sets: Vec<Vec<Token>> = vec![
            vec![],
            vec![Token::E],
            vec![Token::E, Token::E],
            vec![Token::E, s(b""), Token::E],
            vec![Token::N(0), Token::N(u64::MAX)],
            vec![s(b"a\x00b"), Token::E, s(&cat(&[b"a", rs, b"x"]))],
            vec![s(b"\xffbad"), s(b"")],
            vec![s(b"old"), Token::N(42), s(b"tail")],
        ];
        for id in [0_u64, 42, u64::from(u32::MAX)] {
            for parameters in &parameter_sets {
                id_records(records, id, parameters);
            }
        }
        for prefix in [e, i, rs] {
            records.push(format!("serialize 0 S{}", hex(prefix)));
            records.push(format!("public-replace 0 0 S{} N1", hex(prefix)));
            records.push(format!("public-replace 0 99 S{} N1", hex(prefix)));
        }
        records.push("serialize 0 D-1 D-2".into());
        records.push("public-replace 0 0 D-2 D-1".into());
        for index in [0, 99, u64::MAX] {
            records.push(format!("default {index} N1"));
        }
    }

    /// Serialize, clear and each public replacement for one id and parameter set.
    fn id_records(records: &mut Vec<String>, id: u64, parameters: &[Token]) {
        let arguments = parameters.iter().map(token).collect::<Vec<_>>().join(" ");
        records.push(format!("serialize {id} {arguments}"));
        records.push(format!("clear {id} {arguments}"));
        let replacements = [Token::E, s(b""), s(b"n\x00w"), Token::N(15)];
        let pairs = [0, 1, 2, 99].into_iter().flat_map(|index| {
            replacements
                .iter()
                .map(move |replacement| (index, replacement))
        });
        for (index, replacement) in pairs {
            let replacement = token(replacement);
            records.push(format!(
                "public-replace {id} {index} {replacement} {arguments}"
            ));
        }
    }

    /// One compile mode of the retired probe: `NDEBUG` and `WITH_ASSERT`.
    #[derive(Clone, Copy)]
    struct Mode {
        ndebug: bool,
        with_assert: bool,
    }

    /// A failed assertion: libc abort (stderr expression) or the `WITH_ASSERT` handler.
    struct Failed(&'static str);

    /// `StringParameter` from the probe's `Parameter(token)`; D<dec> converts int64 to uint64.
    fn parameter(text: &str) -> StringParameterData<'_> {
        match text.as_bytes()[0] {
            b'E' => StringParameterData::Empty,
            b'N' => StringParameterData::Integer(u64::from_str_radix(&text[1..], 16).unwrap()),
            b'D' => StringParameterData::Integer(text[1..].parse::<i64>().unwrap().cast_unsigned()),
            _ => unreachable!("string parameters are decoded by the caller"),
        }
    }

    /// `LogRustEncodedDiagnostic`: the integer message, replayed against the original input.
    fn log_message(diagnostic: &super::Diagnostic, input: &[u8]) -> Vec<u8> {
        let part = &input[diagnostic.offset..diagnostic.offset + diagnostic.length];
        if diagnostic.kind == crate::integer::INTEGER_NEGATIVE_HEX_OUT_OF_RANGE {
            return [&b"Integer out of range: '"[..], part, b"'"].concat();
        }
        let label: &[u8] = if diagnostic.kind == crate::integer::INTEGER_OUT_OF_RANGE {
            b"Integer out of range"
        } else {
            b"Cannot parse integer"
        };
        let tail = diagnostic.offset + diagnostic.length;
        let tail = &input[tail..tail + diagnostic.tail_length];
        [label, b": '", part, b"'+'", tail, b"'"].concat()
    }

    struct Run {
        mode: Mode,
        stdout: Vec<String>,
    }

    impl Run {
        /// `CopyRustEncoded`: replay diagnostics against the input, assert, then copy.
        fn copy(&mut self, output: &Output, input: &[u8]) -> Result<Vec<u8>, Failed> {
            for diagnostic in output.diagnostics() {
                // The probe's DebugPrint prints each message as hex.
                self.stdout
                    .push(format!("log {}", hex(&log_message(diagnostic, input))));
            }
            let view = output.view();
            // Numeric assertions: !NDEBUG || WITH_ASSERT; string assertions: WITH_ASSERT.
            // The numeric check asserts that the trailing record text is empty.
            let start = view.assertion_offset.min(input.len());
            let record = &input[start..input.len().min(start + view.assertion_length)];
            if self.numeric()
                && view.assertion_kind == super::ASSERTION_NUMERIC_REMAINDER
                && !record.is_empty()
            {
                return Err(Failed(NUMERIC_ASSERTION));
            }
            // assert(len == 0 || (c != SCC_ENCODED && c != SCC_ENCODED_INTERNAL && ...)).
            if self.mode.with_assert
                && view.assertion_kind == super::ASSERTION_ENCODED_PREFIX
                && view.assertion_length != 0
                && matches!(view.assertion_codepoint, 0xe000 | 0xe001 | 0x1e)
            {
                return Err(Failed(STRING_ASSERTION));
            }
            Ok(output.bytes.as_slice().to_vec())
        }

        fn numeric(&self) -> bool {
            !self.mode.ndebug || self.mode.with_assert
        }

        fn string(&self) -> bool {
            self.mode.with_assert
        }

        /// The probe's `Execute` for one record.
        fn execute(&mut self, command: &str) -> Result<(), Failed> {
            let words: Vec<&str> = command.split_whitespace().collect();
            let strings: Vec<Vec<u8>> = words
                .iter()
                .map(|word| {
                    word.strip_prefix('S')
                        .filter(|_| word.len() > 1)
                        .map(unhex)
                        .unwrap_or_default()
                })
                .collect();
            let param = |index: usize| -> StringParameterData<'_> {
                if words[index].starts_with('S') {
                    StringParameterData::String(&strings[index])
                } else {
                    parameter(words[index])
                }
            };
            let output = match words[0] {
                "legacy" | "negative" => {
                    let input = unhex(words[words.len() - 1]);
                    let result = if words[0] == "legacy" {
                        fix_scc_encoded(&input, words[1] == "1")
                    } else {
                        fix_scc_encoded_negative(&input)
                    };
                    // The facade leaves the string unchanged unless the result applies.
                    if result.apply {
                        self.copy(&result, &input)?
                    } else {
                        input
                    }
                }
                "replace" => {
                    // EndianBufferReader::ToValue reads the string up to its terminator.
                    let mut input = unhex(words[3]);
                    input.truncate(input.iter().position(|&b| b == 0).unwrap_or(input.len()));
                    let index = words[1].parse().unwrap();
                    let result =
                        replace_param(&input, index, param(2), self.numeric(), self.string());
                    self.copy(&result, &input)?
                }
                "default" => {
                    let index = words[1].parse().unwrap();
                    let result = replace_param(&[], index, param(2), self.numeric(), self.string());
                    self.copy(&result, &[])?
                }
                mode => {
                    let id = StringID::from_base(words[1].parse().unwrap());
                    let first = if mode == "public-replace" { 4 } else { 2 };
                    let parameters: Vec<_> = (first..words.len()).map(param).collect();
                    let encoded = self.copy(
                        &get_encoded_string_with_args(id, parameters, self.string()),
                        &[],
                    )?;
                    let (input, index, replacement) = match mode {
                        "serialize" => {
                            self.stdout.push(format!("out {}", hex(&encoded)));
                            return Ok(());
                        }
                        // EncodedString::clear(), then ReplaceParam(0, 42).
                        "clear" => (Vec::new(), 0, StringParameterData::Integer(42)),
                        "public-replace" => (encoded, words[2].parse().unwrap(), param(3)),
                        _ => unreachable!("unknown probe command {command}"),
                    };
                    let result =
                        replace_param(&input, index, replacement, self.numeric(), self.string());
                    self.copy(&result, &input)?
                }
            };
            self.stdout.push(format!("out {}", hex(&output)));
            Ok(())
        }
    }

    /// Exit status, stdout lines, and a normalized libc assertion, as the oracle stores them.
    fn outcome(command: &str, mode: Mode) -> String {
        let mut run = Run {
            mode,
            stdout: Vec::new(),
        };
        let result = run.execute(command);
        let mut text = match &result {
            Ok(()) => "0".to_string(),
            Err(_) if !mode.ndebug => "-6".to_string(),
            Err(Failed(expression)) => {
                // NDEBUG + WITH_ASSERT: the probe's AssertFailedError prints and exits 3.
                run.stdout
                    .push(format!("assert {}", hex(expression.as_bytes())));
                "3".to_string()
            }
        };
        for line in &run.stdout {
            text += " ";
            text += line;
        }
        if let (Err(Failed(expression)), false) = (&result, mode.ndebug) {
            text += " abort ";
            text += expression;
        }
        text
    }

    #[test]
    #[cfg_attr(
        not(target_pointer_width = "64"),
        ignore = "oracle captured from the original on 64-bit GNU/Linux; its size_t-dependent outputs differ on 32-bit targets"
    )]
    fn encoded_operations_match_original() {
        let modes = [
            Mode {
                ndebug: false,
                with_assert: false,
            },
            Mode {
                ndebug: false,
                with_assert: true,
            },
            Mode {
                ndebug: true,
                with_assert: false,
            },
            Mode {
                ndebug: true,
                with_assert: true,
            },
        ];
        let records = corpus();
        assert_eq!(records.len(), 882);
        let cases = records.iter().flat_map(|command| {
            modes.iter().map(move |&mode| {
                (
                    format!(
                        "{command} (NDEBUG {}, WITH_ASSERT {})",
                        mode.ndebug, mode.with_assert
                    ),
                    outcome(command, mode),
                )
            })
        });
        let oracle = oracle::parse(ORACLE);
        assert_eq!(oracle::check(&oracle, "encoded", cases), 3528);
    }

    /// A part of `Compose` in `src/tests/string_func.cpp`: a character or a string.
    enum Part<'a> {
        Char(u32),
        Str(&'a str),
    }

    /// `Compose`: the string of the parts in order.
    fn compose(parts: &[Part<'_>]) -> Vec<u8> {
        let mut result = Vec::new();
        for part in parts {
            match part {
                Part::Char(codepoint) => {
                    let encoded = crate::utf8::encode(*codepoint);
                    result.extend_from_slice(&encoded.bytes[..encoded.length]);
                }
                Part::Str(text) => result.extend_from_slice(text.as_bytes()),
            }
        }
        result
    }

    /// The string a native fix leaves: the output when it applies, else the input.
    fn fixed(src: &[u8], output: Output) -> Vec<u8> {
        if output.view().apply == 0 {
            src.to_vec()
        } else {
            output.into_bytes().as_slice().to_vec()
        }
    }

    /// The upstream `FixSCCEncoded` test case's inputs, `fix_code` arguments and
    /// expectations (`src/tests/string_func.cpp` in the original).
    fn upstream_fix_cases() -> Vec<(&'static str, bool, Vec<u8>)> {
        let mut cases = upstream_code_cases().to_vec();
        cases.extend(upstream_parameter_cases());
        cases
    }

    /// The cases of `upstream_fix_cases` up to one numeric parameter.
    fn upstream_code_cases() -> [(&'static str, bool, Vec<u8>); 6] {
        use super::{SCC_ENCODED, SCC_ENCODED_NUMERIC, SCC_RECORD_SEPARATOR};
        use Part::{Char, Str};
        [
            // Test conversion of empty string.
            ("", false, Vec::new()),
            // Test conversion of old code to new code.
            ("\u{E028}0", true, compose(&[Char(SCC_ENCODED), Str("0")])),
            // Test conversion of two old codes to new codes.
            (
                "\u{E028}0:\u{E028}1",
                true,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("0"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED),
                    Str("1"),
                ]),
            ),
            // Test conversion with no parameter.
            ("\u{E000}1", false, compose(&[Char(SCC_ENCODED), Str("1")])),
            // Test conversion with one numeric parameter.
            (
                "\u{E000}22:1",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("22"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_NUMERIC),
                    Str("1"),
                ]),
            ),
            // Test conversion with signed numeric parameter.
            (
                "\u{E000}22:-1",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("22"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_NUMERIC),
                    Str("-1"),
                ]),
            ),
        ]
    }

    /// The cases of `upstream_fix_cases` with two or more parameters.
    fn upstream_parameter_cases() -> [(&'static str, bool, Vec<u8>); 5] {
        use super::{SCC_ENCODED, SCC_ENCODED_NUMERIC, SCC_ENCODED_STRING, SCC_RECORD_SEPARATOR};
        use Part::{Char, Str};
        [
            // Test conversion with two numeric parameters.
            (
                "\u{E000}3:12:2",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("3"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_NUMERIC),
                    Str("12"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_NUMERIC),
                    Str("2"),
                ]),
            ),
            // Test conversion with one string parameter.
            (
                "\u{E000}4:\"Foo\"",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("4"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("Foo"),
                ]),
            ),
            // Test conversion with two string parameters.
            (
                "\u{E000}55:\"Foo\":\"Bar\"",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("55"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("Foo"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("Bar"),
                ]),
            ),
            // Test conversion with two string parameters surrounding a numeric parameter.
            (
                "\u{E000}6:\"Foo\":7CA:\"Bar\"",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("6"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("Foo"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_NUMERIC),
                    Str("7CA"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("Bar"),
                ]),
            ),
            // Test conversion with one sub-string and two string parameters.
            (
                "\u{E000}777:\u{E000}8888:\"Foo\":\"BarBaz\"",
                false,
                compose(&[
                    Char(SCC_ENCODED),
                    Str("777"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED),
                    Str("8888"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("Foo"),
                    Char(SCC_RECORD_SEPARATOR),
                    Char(SCC_ENCODED_STRING),
                    Str("BarBaz"),
                ]),
            ),
        ]
    }

    /// The upstream `FixSCCEncoded` test case, with its inputs and expectations.
    #[test]
    fn fix_scc_encoded_matches_upstream_cases() {
        for (input, fix_code, expected) in upstream_fix_cases() {
            let src = input.as_bytes();
            assert_eq!(
                fixed(src, fix_scc_encoded(src, fix_code)),
                expected,
                "{input:?}"
            );
        }
    }

    /// The upstream `FixSCCEncodedNegative` test case, with its inputs and expectations.
    #[test]
    fn fix_scc_encoded_negative_matches_upstream_cases() {
        use super::{SCC_ENCODED, SCC_ENCODED_NUMERIC, SCC_RECORD_SEPARATOR};
        use Part::{Char, Str};
        let positive = compose(&[
            Char(SCC_ENCODED),
            Str("777"),
            Char(SCC_RECORD_SEPARATOR),
            Char(SCC_ENCODED_NUMERIC),
            Str("ffffffffffffffff"),
        ]);
        let negative = compose(&[
            Char(SCC_ENCODED),
            Str("777"),
            Char(SCC_RECORD_SEPARATOR),
            Char(SCC_ENCODED_NUMERIC),
            Str("-1"),
        ]);

        assert_eq!(fixed(b"", fix_scc_encoded_negative(b"")), b"");
        assert_eq!(
            fixed(&positive, fix_scc_encoded_negative(&positive)),
            positive
        );
        assert_eq!(
            fixed(&negative, fix_scc_encoded_negative(&negative)),
            positive
        );
    }
}
