/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native-locale byte strings; C++ retains owners and native length comparison.

use std::ffi::c_int;

#[allow(unsafe_code)] // Native C runtime bindings, called only by the mapping wrappers.
unsafe extern "C" {
    fn toupper(value: c_int) -> c_int;
    fn tolower(value: c_int) -> c_int;
}

#[allow(unsafe_code)] // Deliberately retains the original native toupper(char) call.
fn upper(byte: u8, signed_char: bool) -> c_int {
    let promoted = if signed_char {
        c_int::from(i8::from_ne_bytes([byte]))
    } else {
        c_int::from(byte)
    };
    // SAFETY: Same native runtime and char promotion as the C++ call. Negative
    // values other than EOF retain historical host behavior outside portable
    // C's specified domain; this port does not make that behavior defined.
    unsafe { toupper(promoted) }
}

#[allow(unsafe_code)] // All u8 values are in tolower's specified domain.
pub(crate) fn lower(byte: u8) -> u8 {
    // SAFETY: Every input is representable as unsigned char, matching C++.
    let mapped = unsafe { tolower(c_int::from(byte)) };
    // C++ narrows the result to char; retain the low byte rather than validate it.
    mapped.to_le_bytes()[0]
}

/// `CaseInsensitiveCharTraits::compare`: compare exactly the paired bytes.
fn case_insensitive_char_traits_compare(left: &[u8], right: &[u8], signed_char: bool) -> i32 {
    for (&left, &right) in left.iter().zip(right) {
        if upper(left, signed_char) < upper(right, signed_char) {
            return -1;
        }
        if upper(left, signed_char) > upper(right, signed_char) {
            return 1;
        }
    }
    0
}

/// `StrCompareIgnoreCase`; length ordering remains the native library's result.
fn str_compare_ignore_case(left: &[u8], right: &[u8], signed_char: bool, length_order: i32) -> i32 {
    let result = case_insensitive_char_traits_compare(left, right, signed_char);
    if result == 0 { length_order } else { result }
}
/// `StrEqualsIgnoreCase`: equal lengths and case-insensitive byte equality.
fn str_equals_ignore_case(left: &[u8], right: &[u8], signed_char: bool) -> bool {
    left.len() == right.len() && case_insensitive_char_traits_compare(left, right, signed_char) == 0
}
/// Whether the target's `char` is signed, as `CHAR_MIN < 0`.
const SIGNED_CHAR: bool = std::ffi::c_char::MIN != 0;

/// `StrCompareIgnoreCase(str1, str2)` for Rust callers, with what `string.cpp`'s facade
/// passes: the target's `char` signedness, and for an equal prefix libstdc++'s
/// `string_view::compare` order of the lengths, their difference clamped to `int`.
pub(crate) fn native_str_compare_ignore_case(str1: &[u8], str2: &[u8]) -> i32 {
    let length_order = if str1.len() >= str2.len() {
        i32::try_from(str1.len() - str2.len()).unwrap_or(i32::MAX)
    } else {
        i32::try_from(str2.len() - str1.len()).map_or(i32::MIN, |difference| -difference)
    };
    str_compare_ignore_case(str1, str2, SIGNED_CHAR, length_order)
}
/// `StrEqualsIgnoreCase(str1, str2)` for Rust callers, with the target's `char` signedness
/// as `string.cpp`'s facade passes it.
pub(crate) fn native_str_equals_ignore_case(str1: &[u8], str2: &[u8]) -> bool {
    str_equals_ignore_case(str1, str2, SIGNED_CHAR)
}
/// `StrContainsIgnoreCase(str, value)` for Rust callers, with the target's `char` signedness
/// as `string.cpp`'s facade passes it.
pub(crate) fn native_str_contains_ignore_case(str: &[u8], value: &[u8]) -> bool {
    str_contains_ignore_case(str, value, SIGNED_CHAR)
}
/// `StrStartsWithIgnoreCase`: compare the prefix only if it fits.
fn str_starts_with_ignore_case(left: &[u8], right: &[u8], signed_char: bool) -> bool {
    left.len() >= right.len() && str_equals_ignore_case(&left[..right.len()], right, signed_char)
}
/// `StrStartsWithIgnoreCase(str, prefix)` for Rust callers, as [`native_str_equals_ignore_case`].
pub(crate) fn native_str_starts_with_ignore_case(str: &[u8], prefix: &[u8]) -> bool {
    str_starts_with_ignore_case(str, prefix, SIGNED_CHAR)
}

/// `StrEndsWithIgnoreCase(str, suffix)` for Rust callers, as [`native_str_equals_ignore_case`].
#[must_use]
pub fn native_str_ends_with_ignore_case(str: &[u8], suffix: &[u8]) -> bool {
    str_ends_with_ignore_case(str, suffix, SIGNED_CHAR)
}

/// `StrEndsWithIgnoreCase`: compare the suffix only if it fits.
fn str_ends_with_ignore_case(left: &[u8], right: &[u8], signed_char: bool) -> bool {
    left.len() >= right.len()
        && str_equals_ignore_case(&left[left.len() - right.len()..], right, signed_char)
}
/// `StrContainsIgnoreCase`: the native case-insensitive view's substring search.
fn str_contains_ignore_case(left: &[u8], right: &[u8], signed_char: bool) -> bool {
    if right.is_empty() {
        return true;
    }
    if right.len() > left.len() {
        return false;
    }
    for start in 0..=left.len() - right.len() {
        if upper(left[start], signed_char) == upper(right[0], signed_char)
            && case_insensitive_char_traits_compare(
                &left[start..start + right.len()],
                right,
                signed_char,
            ) == 0
        {
            return true;
        }
    }
    false
}

/// `strtolower`: lowercase bytes from the original offset, reporting any change.
pub(crate) fn strtolower(bytes: &mut [u8], offset: usize) -> bool {
    let mut changed = false;
    for byte in &mut bytes[offset..] {
        let mapped = lower(*byte);
        changed |= mapped != *byte;
        *byte = mapped;
    }
    changed
}

/// `FormatArrayAsHex`: write a continuous uppercase hex string into its native
/// pre-sized storage. The input and output are disjoint.
pub fn format_array_as_hex(bytes: &[u8], output: &mut [u8]) {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    for (&byte, pair) in bytes.iter().zip(output.as_chunks_mut::<2>().0) {
        pair[0] = DIGITS[usize::from(byte >> 4)];
        pair[1] = DIGITS[usize::from(byte & 15)];
    }
}

/// `FormatArrayAsHex(data)`: [`format_array_as_hex`] into a string of its own.
#[must_use]
pub(crate) fn array_as_hex(data: &[u8]) -> Vec<u8> {
    let mut hex = vec![0; data.len() * 2];
    format_array_as_hex(data, &mut hex);
    hex
}

/// `ConvertHexToBytes(hex, bytes)`: whether `hex` holds exactly the hexadecimal digits of
/// `bytes`, which it is written to.
pub(crate) fn hex_as_array(hex: &[u8], bytes: &mut [u8]) -> bool {
    convert_hex_to_bytes(
        hex.len(),
        bytes.len(),
        |index| hex[index],
        |index, byte| bytes[index] = byte,
    )
}

/// `ConvertHexToBytes`: the hex string must have exactly twice the output
/// length. Read each pair before writing, preserving partial writes on failure.
/// Call-local byte accessors retain defined overlapping-span behavior without
/// creating overlapping Rust references or allocating temporary storage.
fn convert_hex_to_bytes(
    length: usize,
    output_length: usize,
    mut read: impl FnMut(usize) -> u8,
    mut write: impl FnMut(usize, u8),
) -> bool {
    if output_length != length / 2 {
        return false;
    }
    /* Hex-string lengths are always divisible by 2. */
    if !length.is_multiple_of(2) {
        return false;
    }
    for index in 0..output_length {
        let hi = convert_hex_nibble_to_byte(read(index * 2));
        let lo = convert_hex_nibble_to_byte(read(index * 2 + 1));
        let (Some(hi), Some(lo)) = (hi, lo) else {
            return false;
        };
        write(index, (hi << 4) | lo);
    }
    true
}

pub use openttd_core::byte_strings::TrimResult;

/// `StrTrimView`: return the retained substring or a default null view.
fn str_trim_view(bytes: &[u8], set: &[u8]) -> TrimResult {
    openttd_core::byte_strings::trim_view_offsets(bytes, set)
}

/// `ConvertHexNibbleToByte`: a hex digit, or no value for the original -1.
fn convert_hex_nibble_to_byte(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte + 10 - b'A'),
        b'a'..=b'f' => Some(byte + 10 - b'a'),
        _ => None,
    }
}

#[allow(unsafe_code)] // Shared span creation, preserving null for empty inputs.
pub(crate) unsafe fn borrowed<'a>(data: *const u8, length: usize) -> &'a [u8] {
    if length == 0 {
        &[]
    } else {
        // SAFETY: Each exported caller documents this live immutable span.
        unsafe { std::slice::from_raw_parts(data, length) }
    }
}

/// `StrCompareIgnoreCase` using native toupper(char); `length_order` is the native
/// library's result for an equal prefix.
///
/// # Safety
/// Spans follow `byte_strings_ffi.h`: nonempty spans are readable for the call, empty spans
/// permit null and read-only spans may overlap. The native C locale must not change
/// concurrently.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_str_compare_ignore_case(
    left: *const u8,
    left_length: usize,
    right: *const u8,
    right_length: usize,
    signed_char: u8,
    length_order: i32,
) -> i32 {
    // SAFETY: Both caller-provided spans satisfy the documented shared borrow.
    let (left, right) = unsafe { (borrowed(left, left_length), borrowed(right, right_length)) };
    str_compare_ignore_case(left, right, signed_char != 0, length_order)
}

/// `StrEqualsIgnoreCase` using native toupper(char).
///
/// # Safety
/// The spans and locale follow `openttd_rust_str_compare_ignore_case`'s contract.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_str_equals_ignore_case(
    left: *const u8,
    left_length: usize,
    right: *const u8,
    right_length: usize,
    signed_char: u8,
) -> u8 {
    // SAFETY: Both caller-provided spans satisfy the documented shared borrow.
    let (left, right) = unsafe { (borrowed(left, left_length), borrowed(right, right_length)) };
    u8::from(str_equals_ignore_case(left, right, signed_char != 0))
}

/// `StrStartsWithIgnoreCase` using native toupper(char).
///
/// # Safety
/// The spans and locale follow `openttd_rust_str_compare_ignore_case`'s contract.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_str_starts_with_ignore_case(
    str: *const u8,
    str_length: usize,
    prefix: *const u8,
    prefix_length: usize,
    signed_char: u8,
) -> u8 {
    // SAFETY: Both caller-provided spans satisfy the documented shared borrow.
    let (str, prefix) = unsafe { (borrowed(str, str_length), borrowed(prefix, prefix_length)) };
    u8::from(str_starts_with_ignore_case(str, prefix, signed_char != 0))
}

/// `StrEndsWithIgnoreCase` using native toupper(char).
///
/// # Safety
/// The spans and locale follow `openttd_rust_str_compare_ignore_case`'s contract.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_str_ends_with_ignore_case(
    str: *const u8,
    str_length: usize,
    suffix: *const u8,
    suffix_length: usize,
    signed_char: u8,
) -> u8 {
    // SAFETY: Both caller-provided spans satisfy the documented shared borrow.
    let (str, suffix) = unsafe { (borrowed(str, str_length), borrowed(suffix, suffix_length)) };
    u8::from(str_ends_with_ignore_case(str, suffix, signed_char != 0))
}

/// `StrContainsIgnoreCase` using native toupper(char).
///
/// # Safety
/// The spans and locale follow `openttd_rust_str_compare_ignore_case`'s contract.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_str_contains_ignore_case(
    str: *const u8,
    str_length: usize,
    value: *const u8,
    value_length: usize,
    signed_char: u8,
) -> u8 {
    // SAFETY: Both caller-provided spans satisfy the documented shared borrow.
    let (str, value) = unsafe { (borrowed(str, str_length), borrowed(value, value_length)) };
    u8::from(str_contains_ignore_case(str, value, signed_char != 0))
}

/// Encode uppercase hex into caller-owned storage.
///
/// # Safety
/// The readable input and exclusive writable output are disjoint live initialized
/// allocations, each length <= `isize::MAX`; output length is exactly 2 * length.
/// Empty spans may be null. No pointer is retained or ownership transferred.
/// Panic aborts and this ABI never unwinds.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_bytes_hex_encode(
    data: *const u8,
    length: usize,
    output: *mut u8,
) {
    // SAFETY: Caller provides disjoint input and twice-sized initialized output.
    let bytes = unsafe { crate::services::ffi_slice(data, length) };
    // SAFETY: Exactly twice the input length, exclusive and disjoint.
    let output = unsafe { crate::services::ffi_slice_mut(output, length * 2) };
    format_array_as_hex(bytes, output);
}

/// Decode hex sequentially, preserving partial writes and legal overlapping views.
///
/// # Safety
/// Nonempty hex is initialized readable bytes; output is writable and may be uninitialized
/// except bytes also read through overlapping input. Both nibbles are read before each write,
/// and later reads see earlier writes, as in C++. Empty spans permit null; spans follow
/// `byte_strings_ffi.h`'s live-allocation, extent and exclusive-access contract.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_bytes_hex_decode(
    hex: *const u8,
    length: usize,
    output: *mut u8,
    output_length: usize,
) -> u8 {
    u8::from(convert_hex_to_bytes(
        length,
        output_length,
        // SAFETY: The core reads only the validated caller input extent.
        |index| unsafe { hex.add(index).read() },
        // SAFETY: Each output index is within the live writable extent. All
        // reads of its input pair finish first, including for overlapping views.
        |index, byte| unsafe { output.add(index).write(byte) },
    ))
}

/// Return byte-set trim offsets without allocating or retaining views.
///
/// # Safety
/// Both spans have the readable shared-span contract of
/// `openttd_rust_str_compare_ignore_case`,
/// allowing read-only overlap and null for empty. No pointer is retained; panic
/// aborts and this ABI never unwinds.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_bytes_trim(
    data: *const u8,
    length: usize,
    set: *const u8,
    set_length: usize,
) -> TrimResult {
    // SAFETY: Caller supplies two immutable live spans for this call.
    let (bytes, set) = unsafe { (borrowed(data, length), borrowed(set, set_length)) };
    str_trim_view(bytes, set)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRustByteTrim" ["probe"] => TrimResult {
        offset,
        length,
    };
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod comparison_tests {
    //! Original-only `byte-strings-comparison.cpp` observations (#736 U) through the
    //! production exports and internal Rust bodies, under each captured glibc locale; see the
    //! oracle header.
    use super::{
        openttd_rust_bytes_hex_encode, openttd_rust_str_compare_ignore_case,
        openttd_rust_str_contains_ignore_case, openttd_rust_str_ends_with_ignore_case,
        openttd_rust_str_starts_with_ignore_case,
    };
    use crate::oracle;
    use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, trim_view_offsets};
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::ffi::{CStr, c_char, c_int};
    use std::fmt::Write as _;

    const ORACLE: &str = include_str!("byte_strings/comparison-oracle.txt");
    const LC_ALL: c_int = 6;

    fn token(value: &[u8]) -> String {
        if value.is_empty() {
            return "-".to_owned();
        }
        value.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    }

    /// `byte-strings-comparison.py::corpus` at 305ac20c28, then `dict.fromkeys`.
    fn corpus() -> Vec<String> {
        let mut out = vec!["null -".to_owned()];
        case_records(&mut out);
        hex_records(&mut out);
        trim_records(&mut out);
        let mut seen = HashSet::new();
        out.retain(|record| seen.insert(record.clone()));
        out
    }

    fn case_records(out: &mut Vec<String>) {
        let values: [&[u8]; 18] = [
            b"",
            b"a",
            b"A",
            b"aa",
            b"aA",
            b"b",
            b"ababa",
            b"aba",
            b"abab",
            b"BAB",
            b"absent",
            b"abc",
            b"c",
            b"\x00",
            b"a\x00B",
            b"A\x00b",
            b"\x00b",
            b"x\x00a\x00Bz",
        ];
        for left in values {
            for right in values {
                out.push(format!("pair {} {}", token(left), token(right)));
            }
        }
        for byte in 0..=u8::MAX {
            let value = [byte];
            for right in [b"\x00", b"A", b"\x7f", b"\xff", &value] {
                out.push(format!("pair {} {}", token(&value), token(right)));
            }
            for offset in 0..4 {
                out.push(format!("lower {} {offset}", token(&[b'A', byte, b'Z'])));
            }
            out.push(format!("encode {}", token(&value)));
            for pair in [[b'1', byte], [byte, b'1']] {
                out.push(format!("decode {} 1", token(&pair)));
            }
        }
        let all: Vec<u8> = (0..=u8::MAX).collect();
        for value in [&b""[..], b"lower", b"UPPER", b"Aa\x00Z", &all] {
            out.push(format!("encode {}", token(value)));
            let mut offsets = vec![0, value.len() / 2, value.len()];
            offsets.dedup();
            for offset in offsets {
                out.push(format!("lower {} {offset}", token(value)));
            }
        }
    }

    fn hex_records(out: &mut Vec<String>) {
        let decodes: [&[u8]; 14] = [
            b"",
            b"1",
            b"12",
            b"123",
            b"1234",
            b"12g4",
            b"123g",
            b"g234",
            b"1g34",
            b"123456789abcdef0",
            b"123456789ABCDEF0",
            b"123456g8",
            b"12\x0034",
            b"12\xff4",
        ];
        for value in decodes {
            for length in 0..6 {
                out.push(format!("decode {} {length}", token(value)));
            }
        }
        let all: Vec<u8> = (0..=u8::MAX).collect();
        out.push(format!("decode {} 256", token(to_hex(&all).as_bytes())));
        for value in [
            &b"12345678"[..],
            b"1234g678",
            b"1234567g",
            b"g2345678",
            b"1234567",
        ] {
            let backing = [&b"\xa5\xa5"[..], value, &[0xa5; 12]].concat();
            for offset in 0..11 {
                for length in [value.len() / 2, value.len() / 2 + 1] {
                    let record = format!(
                        "overlap {} 2 {} {offset} {length}",
                        token(&backing),
                        value.len()
                    );
                    out.push(record);
                }
            }
        }
    }

    fn trim_records(out: &mut Vec<String>) {
        let all: Vec<u8> = (0..=u8::MAX).collect();
        let trims: [&[u8]; 12] = [
            b"",
            b" ",
            b" \t\x0b\x0c\r ",
            b"\n",
            b" \n ",
            b"  a  b  ",
            b"\x00",
            b"\x00a\x00",
            b"\xff\x00a\xff",
            b"\xff\xff",
            b"aaaa",
            b"xabxx",
        ];
        let sets: [&[u8]; 8] = [
            b"",
            b" \t\x0b\x0c\r",
            b"\x00",
            b"\xff",
            b"\xff\x00",
            b"a",
            b"x",
            &all,
        ];
        for value in trims {
            out.push(format!("inplace {}", token(value)));
            for set in sets {
                out.push(format!("trim {} {}", token(value), token(set)));
            }
        }
    }

    fn from_hex(token: &str) -> Vec<u8> {
        if token == "-" {
            return Vec::new();
        }
        (0..token.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&token[i..i + 2], 16).unwrap())
            .collect()
    }

    /// The probe's uppercase `ToHex`.
    fn to_hex(value: &[u8]) -> String {
        if value.is_empty() {
            return "-".to_owned();
        }
        value.iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02X}");
            s
        })
    }

    /// The test's only unsafe calls: libc locale switching and the production exports over
    /// this test's live buffers.
    struct Native;

    #[expect(
        unsafe_code,
        reason = "oracle replay switches the C locale and calls remaining byte-string FFI exports"
    )]
    impl Native {
        /// Candidate `RustByteCase`: C++ computes the libstdc++ `string_view::compare` length
        /// order (difference clamped to int) for mode 0; Rust maps and compares the bytes.
        fn case(left: &[u8], right: &[u8], mode: u8, signed: bool) -> i32 {
            if mode == 1 {
                return i32::from(super::str_equals_ignore_case(left, right, signed));
            }
            let length_order = if mode != 0 {
                0
            } else if left.len() >= right.len() {
                i32::try_from(left.len() - right.len()).unwrap_or(i32::MAX)
            } else {
                i32::try_from(right.len() - left.len()).map_or(i32::MIN, |d| -d)
            };
            // SAFETY: Live immutable spans for the call.
            unsafe {
                Self::case_raw(
                    left.as_ptr(),
                    left.len(),
                    right.as_ptr(),
                    right.len(),
                    mode,
                    signed,
                    length_order,
                )
            }
        }

        /// The recorded mode's export: 0 compare, 2 prefix, 3 suffix, 4 contains.
        ///
        /// # Safety
        /// The spans meet the exports' shared-span contract.
        unsafe fn case_raw(
            left: *const u8,
            left_length: usize,
            right: *const u8,
            right_length: usize,
            mode: u8,
            signed: bool,
            length_order: i32,
        ) -> i32 {
            type Flag = unsafe extern "C" fn(*const u8, usize, *const u8, usize, u8) -> u8;
            const FLAGS: [Flag; 3] = [
                openttd_rust_str_starts_with_ignore_case,
                openttd_rust_str_ends_with_ignore_case,
                openttd_rust_str_contains_ignore_case,
            ];
            let signed = u8::from(signed);
            // SAFETY: The caller's spans meet every export's contract.
            unsafe {
                if mode == 0 {
                    openttd_rust_str_compare_ignore_case(
                        left,
                        left_length,
                        right,
                        right_length,
                        signed,
                        length_order,
                    )
                } else {
                    i32::from(FLAGS[usize::from(mode - 2)](
                        left,
                        left_length,
                        right,
                        right_length,
                        signed,
                    ))
                }
            }
        }

        fn execute(record: &str, signed: bool) -> String {
            let fields: Vec<&str> = record.split(' ').collect();
            let mut left = from_hex(fields[1]);
            match fields[0] {
                "pair" => {
                    let right = from_hex(fields[2]);
                    let r: Vec<i32> = (0..5)
                        .map(|mode| Self::case(&left, &right, mode, signed))
                        .collect();
                    // No ICU in the probe build: StrNaturalContainsIgnoreCase is StrContainsIgnoreCase.
                    format!("{} {} {} {} {} {}", r[0], r[1], r[2], r[3], r[4], r[4])
                }
                "lower" => {
                    let offset = fields[2].parse().unwrap();
                    let changed = u8::from(super::strtolower(&mut left, offset));
                    format!("{changed} {}", to_hex(&left))
                }
                "encode" => {
                    let mut text = vec![0; left.len() * 2];
                    // SAFETY: Disjoint input and twice-sized output.
                    unsafe {
                        openttd_rust_bytes_hex_encode(left.as_ptr(), left.len(), text.as_mut_ptr());
                    }
                    to_hex(&text)
                }
                "decode" => {
                    let size: usize = fields[2].parse().unwrap();
                    let mut backing = vec![0xa5_u8; size + 2];
                    let result = u8::from(super::hex_as_array(&left, &mut backing[1..=size]));
                    format!("{result} {}", to_hex(&backing))
                }
                "overlap" => {
                    let n: Vec<usize> = fields[2..6].iter().map(|f| f.parse().unwrap()).collect();
                    let cells = Cell::from_mut(left.as_mut_slice()).as_slice_of_cells();
                    let result = u8::from(super::convert_hex_to_bytes(
                        n[1],
                        n[3],
                        |index| cells[n[0] + index].get(),
                        |index, byte| cells[n[2] + index].set(byte),
                    ));
                    format!("{result} {}", to_hex(&left))
                }
                "trim" => {
                    let set = from_hex(fields[2]);
                    let r = trim_view_offsets(&left, &set);
                    if r.length == 0 {
                        "1 - 0 -".to_owned()
                    } else {
                        format!(
                            "0 {} {} {}",
                            r.offset,
                            r.length,
                            to_hex(&left[r.offset..r.offset + r.length])
                        )
                    }
                }
                "inplace" => {
                    let r = trim_view_offsets(&left, WHITESPACE_NO_NEWLINE);
                    let kept = if r.length == 0 {
                        &[][..]
                    } else {
                        &left[r.offset..r.offset + r.length]
                    };
                    to_hex(kept)
                }
                "null" => {
                    let null = std::ptr::null();
                    // SAFETY: Null empty spans are permitted by every remaining export.
                    let (cmp, flags) = unsafe {
                        (
                            Self::case_raw(null, 0, null, 0, 0, signed, 0),
                            [2, 3, 4].map(|mode| Self::case_raw(null, 0, null, 0, mode, signed, 0)),
                        )
                    };
                    let equal = i32::from(super::str_equals_ignore_case(&[], &[], signed));
                    let decoded = u8::from(super::hex_as_array(&[], &mut []));
                    let trim = trim_view_offsets(&[], &[]);
                    format!(
                        "{cmp} {equal} {} {} {} {decoded} {}",
                        flags[0],
                        flags[1],
                        flags[2],
                        u8::from(trim.length == 0)
                    )
                }
                other => panic!("unknown record {other}"),
            }
        }

        fn set_locale(name: &CStr) -> bool {
            unsafe extern "C" {
                fn setlocale(category: c_int, locale: *const c_char) -> *mut c_char;
            }
            // SAFETY: NUL-terminated name; this module's only test switches the C locale.
            !unsafe { setlocale(LC_ALL, name.as_ptr()) }.is_null()
        }
    }

    #[test]
    fn byte_strings_match_original_in_each_locale_and_char_signedness() {
        let o = oracle::parse(ORACLE);
        let records = corpus();
        assert_eq!(records.len(), 3699);
        for locale in [c"C", c"POSIX", c"C.utf8", c"en_US.utf8"] {
            if !Native::set_locale(locale) {
                assert!(
                    locale != c"C" && locale != c"POSIX",
                    "required locale {locale:?} missing"
                );
                eprintln!("byte-strings oracle: locale {locale:?} unavailable; skipped");
                continue;
            }
            let actual = records.iter().map(|record| {
                let (signed, unsigned) = (
                    Native::execute(record, true),
                    Native::execute(record, false),
                );
                let output = if signed == unsigned {
                    signed
                } else {
                    format!("{signed} ~ {unsigned}")
                };
                (format!("{locale:?} {record}"), output)
            });
            oracle::check(&o, "records", actual.collect::<Vec<_>>());
        }
        assert!(Native::set_locale(c"C"));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        array_as_hex, format_array_as_hex, hex_as_array, native_str_compare_ignore_case,
        native_str_equals_ignore_case,
    };
    use crate::network_client::str_trim_in_place;

    #[test]
    fn str_compare_ignore_case_strings() {
        /* Same string, with different cases. */
        assert_eq!(native_str_compare_ignore_case(b"", b""), 0);
        assert_eq!(native_str_compare_ignore_case(b"a", b"a"), 0);
        assert_eq!(native_str_compare_ignore_case(b"a", b"A"), 0);
        assert_eq!(native_str_compare_ignore_case(b"A", b"a"), 0);
        assert_eq!(native_str_compare_ignore_case(b"A", b"A"), 0);

        /* Not the same string. */
        assert!(native_str_compare_ignore_case(b"", b"b") < 0);
        assert!(native_str_compare_ignore_case(b"a", b"") > 0);

        assert!(native_str_compare_ignore_case(b"a", b"b") < 0);
        assert!(native_str_compare_ignore_case(b"b", b"a") > 0);
        assert!(native_str_compare_ignore_case(b"a", b"B") < 0);
        assert!(native_str_compare_ignore_case(b"b", b"A") > 0);
        assert!(native_str_compare_ignore_case(b"A", b"b") < 0);
        assert!(native_str_compare_ignore_case(b"B", b"a") > 0);

        assert!(native_str_compare_ignore_case(b"a", b"aa") < 0);
        assert!(native_str_compare_ignore_case(b"aa", b"a") > 0);
    }

    #[test]
    fn str_compare_ignore_case_subslices() {
        /* Uses interior subslices of one buffer to catch reads past the slice length. */
        let base = b"aaAbB";

        /* Same string, with different cases. */
        assert_eq!(native_str_compare_ignore_case(&base[0..0], &base[1..1]), 0);
        assert_eq!(native_str_compare_ignore_case(&base[0..1], &base[1..2]), 0);
        assert_eq!(native_str_compare_ignore_case(&base[0..1], &base[2..3]), 0);
        assert_eq!(native_str_compare_ignore_case(&base[2..3], &base[1..2]), 0);
        assert_eq!(native_str_compare_ignore_case(&base[2..3], &base[2..3]), 0);

        /* Not the same string. */
        assert!(native_str_compare_ignore_case(&base[3..3], &base[3..4]) < 0);
        assert!(native_str_compare_ignore_case(&base[0..1], &base[0..0]) > 0);

        assert!(native_str_compare_ignore_case(&base[0..1], &base[3..4]) < 0);
        assert!(native_str_compare_ignore_case(&base[3..4], &base[0..1]) > 0);
        assert!(native_str_compare_ignore_case(&base[0..1], &base[4..5]) < 0);
        assert!(native_str_compare_ignore_case(&base[3..4], &base[2..3]) > 0);
        assert!(native_str_compare_ignore_case(&base[2..3], &base[3..4]) < 0);
        assert!(native_str_compare_ignore_case(&base[4..5], &base[0..1]) > 0);

        assert!(native_str_compare_ignore_case(&base[0..1], &base[0..2]) < 0);
        assert!(native_str_compare_ignore_case(&base[0..2], &base[0..1]) > 0);
    }

    #[test]
    fn str_equals_ignore_case_strings() {
        /* Same string, with different cases. */
        assert!(native_str_equals_ignore_case(b"", b""));
        assert!(native_str_equals_ignore_case(b"a", b"a"));
        assert!(native_str_equals_ignore_case(b"a", b"A"));
        assert!(native_str_equals_ignore_case(b"A", b"a"));
        assert!(native_str_equals_ignore_case(b"A", b"A"));

        /* Not the same string. */
        assert!(!native_str_equals_ignore_case(b"", b"b"));
        assert!(!native_str_equals_ignore_case(b"a", b""));
        assert!(!native_str_equals_ignore_case(b"a", b"b"));
        assert!(!native_str_equals_ignore_case(b"b", b"a"));
        assert!(!native_str_equals_ignore_case(b"a", b"aa"));
        assert!(!native_str_equals_ignore_case(b"aa", b"a"));
    }

    #[test]
    fn str_equals_ignore_case_subslices() {
        /* Uses interior subslices of one buffer to catch reads past the slice length. */
        let base = b"aaAb";

        /* Same string, with different cases. */
        assert!(native_str_equals_ignore_case(&base[0..0], &base[1..1]));
        assert!(native_str_equals_ignore_case(&base[0..1], &base[1..2]));
        assert!(native_str_equals_ignore_case(&base[0..1], &base[2..3]));
        assert!(native_str_equals_ignore_case(&base[2..3], &base[1..2]));
        assert!(native_str_equals_ignore_case(&base[2..3], &base[2..3]));

        /* Not the same string. */
        assert!(!native_str_equals_ignore_case(&base[3..3], &base[3..4]));
        assert!(!native_str_equals_ignore_case(&base[0..1], &base[0..0]));
        assert!(!native_str_equals_ignore_case(&base[0..1], &base[3..4]));
        assert!(!native_str_equals_ignore_case(&base[3..4], &base[0..1]));
        assert!(!native_str_equals_ignore_case(&base[0..1], &base[0..2]));
        assert!(!native_str_equals_ignore_case(&base[0..2], &base[0..1]));
    }

    #[test]
    fn format_array_as_hex_vectors() {
        assert_eq!(array_as_hex(&[]), b"");
        assert_eq!(array_as_hex(&[0x12]), b"12");
        assert_eq!(array_as_hex(&[0x13, 0x38, 0x42, 0xAF]), b"133842AF");

        let mut empty = [];
        format_array_as_hex(&[], &mut empty);
        let mut single = [0_u8; 2];
        format_array_as_hex(&[0x12], &mut single);
        assert_eq!(&single, b"12");
        let mut four = [0_u8; 8];
        format_array_as_hex(&[0x13, 0x38, 0x42, 0xAF], &mut four);
        assert_eq!(&four, b"133842AF");
    }

    #[test]
    fn convert_hex_to_bytes_vectors() {
        assert!(hex_as_array(b"", &mut []));
        assert!(!hex_as_array(b"1", &mut []));
        assert!(!hex_as_array(b"12", &mut []));

        let mut bytes1 = [0xA5_u8; 1];
        assert!(!hex_as_array(b"1", &mut bytes1));
        assert!(hex_as_array(b"12", &mut bytes1));
        assert_eq!(bytes1, [0x12]);
        assert!(!hex_as_array(b"123", &mut bytes1));
        assert!(!hex_as_array(b"1g", &mut bytes1));
        assert!(!hex_as_array(b"g1", &mut bytes1));

        let mut bytes2 = [0xA5_u8; 2];
        assert!(!hex_as_array(b"12", &mut bytes2));
        assert!(hex_as_array(b"1234", &mut bytes2));
        assert_eq!(bytes2, [0x12, 0x34]);

        let mut bytes3 = [0xA5_u8; 8];
        assert!(hex_as_array(b"123456789abcdef0", &mut bytes3));
        assert_eq!(bytes3, [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0]);

        bytes3 = [0xA5_u8; 8];
        assert!(hex_as_array(b"123456789ABCDEF0", &mut bytes3));
        assert_eq!(bytes3, [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0]);
    }

    #[test]
    fn str_trim_in_place_vectors() {
        const CASES: [(&[u8], &[u8]); 7] = [
            (b"a", b"a"),
            (b"  a", b"a"),
            (b"a  ", b"a"),
            (b"  a   ", b"a"),
            (b"  a  b  c  ", b"a  b  c"),
            (b"   ", b""),
            (b"  \r\x0c\t  ", b""),
        ];
        for (input, expected) in CASES {
            let mut value = input.to_vec();
            str_trim_in_place(&mut value);
            assert_eq!(value, expected);
        }
    }
}
