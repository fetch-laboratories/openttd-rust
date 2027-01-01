/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `StringConsumer::ParseIntegerBase` and `StringConsumer::SkipIntegerBase` FFI exports
//! and native assertions over `openttd-core::integer`.

use crate::services_assert::native_assert;
use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, trim_view};
pub use openttd_core::integer::IntegerResult;
pub(crate) use openttd_core::integer::{INTEGER_NEGATIVE_HEX_OUT_OF_RANGE, INTEGER_OUT_OF_RANGE};

/// `ParseIntegerBase<T>`, preserving native base assertions over [`openttd_core::integer::parse`].
pub(crate) fn parse(src: &[u8], base: u8, width: u8, signed: bool, clamp: bool) -> IntegerResult {
    if base != 0 {
        // We only support these bases when skipping.
        native_assert!(base == 8 || base == 10 || base == 16);
    }
    openttd_core::integer::parse(src, base, width, signed, clamp)
}

/// `SkipIntegerBase`, preserving native base assertions over [`openttd_core::integer::skip`].
pub(crate) fn skip(src: &[u8], base: u8) -> usize {
    if base != 0 && !matches!(base, 8 | 10 | 16) {
        native_assert!(false);
    }
    openttd_core::integer::skip(src, base)
}

/// `ParseInteger<T>(arg, base)` for an integer of `width` bits: the number, with leading and
/// trailing whitespace accepted, or `None` for any other text around it or no number.
#[must_use]
pub fn parse_integer(arg: &[u8], base: u8, width: u8, signed: bool) -> Option<u64> {
    parse_whole(arg, base, width, signed, false)
}

/// `ParseInteger<uint32_t>(arg, base, true)`: as [`parse_integer`], but a number that is too large
/// or too small becomes the nearest one of the type.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the number is one of 32 bits already"
)]
#[must_use]
pub fn parse_integer_clamped(arg: &[u8], base: u8) -> Option<u32> {
    parse_whole(arg, base, 32, false, true).map(|value| value as u32)
}

/// `ParseInteger<int32_t>(arg, base, true)`, as [`parse_integer_clamped`].
#[expect(
    clippy::cast_possible_truncation,
    reason = "the number is one of 32 bits already"
)]
#[must_use]
pub fn parse_signed_integer_clamped(arg: &[u8], base: u8) -> Option<i32> {
    parse_whole(arg, base, 32, true, true).map(|value| value as i32)
}

/// `ParseInteger<int64_t>(arg, base, true)`, as [`parse_integer_clamped`].
#[must_use]
pub fn parse_signed_integer_clamped_i64(arg: &[u8], base: u8) -> Option<i64> {
    parse_whole(arg, base, 64, true, true).map(u64::cast_signed)
}

/// `ParseInteger<uint64_t>(arg, base, true)`, as [`parse_integer_clamped`].
#[must_use]
pub fn parse_u64_clamped(arg: &[u8], base: u8) -> Option<u64> {
    parse_whole(arg, base, 64, false, true)
}

/// The body of `ParseInteger`.
fn parse_whole(arg: &[u8], base: u8, width: u8, signed: bool, clamp: bool) -> Option<u64> {
    let arg = trim_view(arg, WHITESPACE_NO_NEWLINE);
    let result = parse(arg, base, width, signed, clamp);
    (result.length != 0 && result.length == arg.len()).then_some(result.value_bits)
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRustIntegerResult" ["probe"] => IntegerResult {
        value_bits,
        length,
        error_offset,
        error_length,
        error_kind,
    };
}

/// `StringConsumer::ParseIntegerBase` for C++. Base is 0, 8, 10 or 16 and width 1 to 64;
/// `signed` and `clamp` are 0 or 1.
///
/// # Safety
/// `src` and `length` meet [`crate::utf8::borrow`]'s byte-span contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_parse_integer(
    src: *const u8,
    length: usize,
    base: u8,
    width: u8,
    signed: u8,
    clamp: u8,
) -> IntegerResult {
    let bytes = if length == 0 {
        &[]
    } else {
        // SAFETY: The byte-span contract of this function.
        unsafe { std::slice::from_raw_parts(src, length) }
    };
    parse(bytes, base, width, signed != 0, clamp != 0)
}

/// `StringConsumer::SkipIntegerBase` for C++: the lexical length of the integer, whether or
/// not it parses. Base is 0, 8, 10 or 16.
///
/// # Safety
/// `src` and `length` meet [`crate::utf8::borrow`]'s byte-span contract.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export that borrows its byte span")]
pub unsafe extern "C" fn openttd_rust_skip_integer(
    src: *const u8,
    length: usize,
    base: u8,
) -> usize {
    let bytes = if length == 0 {
        &[]
    } else {
        // SAFETY: The byte-span contract of this function.
        unsafe { std::slice::from_raw_parts(src, length) }
    };
    skip(bytes, base)
}

/// Retired `tools/integer_probe.cpp` API stream (#736 U), frozen from the pinned original in
/// `integer/probe-oracle.txt`: `PeekIntegerBase`, `TryReadIntegerBase`, `ReadIntegerBase`
/// (with its logged diagnostics), `SkipIntegerBase` and `ParseInteger` for every width,
/// signedness, base and clamp over the `compare-integers.py` `cases()` corpus.
#[cfg(test)]
pub(crate) mod tests {
    use crate::consumer::tests::{Consumer, hex_or_dash, messages, parse_integer};

    /// `ParseIntegerBase` asserts a supported base after the base-0 prefixes.
    #[test]
    fn parse_asserts_a_supported_base() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let _ = super::parse(b"12", 7, 32, false, false);
        unreachable!("base 7 fails the assertion");
    }

    /// `SkipIntegerBase` reaches `assert(false)` for an unsupported base.
    #[test]
    fn skip_asserts_a_supported_base() {
        crate::services_assert::isolate_test!(isolate_test_exit);
        let _ = super::skip(b"12", 7);
        unreachable!("base 7 fails the assertion");
    }

    fn octal(value: u128) -> String {
        format!("{value:o}")
    }

    /// `cases()` samples for one width, deduplicated in first-appearance order.
    pub(crate) fn samples(width: u32) -> Vec<Vec<u8>> {
        let mut samples: Vec<Vec<u8>> = [
            &b""[..],
            b"-",
            b"+1",
            b" 1",
            b"0x",
            b"-0x",
            b"0X-1",
            b"0x-1",
            b"0x-",
            b"-0x-1",
            b"0x+1",
            b"01",
            b"0129",
            b"0y",
            b"0x0x1",
            b"42\x00junk",
            b"x\x00\xff\n",
            b"0x\x00\xffab",
            b"999999999999999999999999999999999999999999x\x00\xff\nmore",
        ]
        .iter()
        .map(|sample| sample.to_vec())
        .collect();
        let half = 1_u128 << (width - 1);
        let full = 1_u128 << width;
        let mut bounds = vec![0, 1, half - 1, half, half + 1, full - 1, full, full + 1];
        bounds.sort_unstable();
        bounds.dedup();
        for value in bounds {
            let decimal = value.to_string();
            let hexadecimal = format!("{value:x}");
            let octal = octal(value);
            for text in [
                decimal.clone(),
                format!("-{decimal}"),
                format!("{decimal}xyz!tail"),
                format!("0x{hexadecimal}"),
                format!("-0x{hexadecimal}"),
                hexadecimal.clone(),
                format!("-{hexadecimal}"),
                octal.clone(),
                format!("-{octal}"),
            ] {
                samples.push(text.into_bytes());
            }
        }
        let mut seen = std::collections::HashSet::new();
        samples.retain(|sample| seen.insert(sample.clone()));
        samples
    }

    /// One probe line: peek, try-read, read (default 42, with diagnostics), skip, parse.
    fn probe(src: &[u8], width: u8, signed: bool, base: u8, clamp: bool) -> String {
        let mut peek = Consumer::new(src);
        let (len, value) = peek.peek_integer(base, width, signed, clamp);
        let mut attempt = Consumer::new(src);
        let tried = attempt.try_read_integer(base, width, signed, clamp);
        let mut read = Consumer::new(src);
        let result = read.read_integer(base, width, signed, 42, clamp);
        let mut skip = Consumer::new(src);
        skip.skip_integer(base);
        let whole = parse_integer(src, base, width, signed, clamp);
        format!(
            "{len} {value} {} {} {} {} {result} {} {} {} {} {}",
            peek.position,
            u8::from(tried.is_some()),
            tried.unwrap_or(42),
            attempt.position,
            read.position,
            skip.position,
            u8::from(whole.is_some()),
            whole.unwrap_or(42),
            messages(&read.log),
        )
    }

    /// `cases()` loop order outside the samples: width, signedness, base, clamp.
    fn modes() -> impl Iterator<Item = (u8, bool, u8, bool)> {
        let types = [8_u8, 16, 32, 64]
            .into_iter()
            .flat_map(|width| [(width, false), (width, true)]);
        let bases =
            types.flat_map(|(width, signed)| [0_u8, 8, 10, 16].map(|base| (width, signed, base)));
        bases.flat_map(|(width, signed, base)| {
            [(width, signed, base, false), (width, signed, base, true)]
        })
    }

    #[test]
    fn integer_probe_api_matches_original() {
        let oracle = crate::oracle::parse(include_str!("integer/probe-oracle.txt"));
        let mut cases = Vec::new();
        for (width, signed, base, clamp) in modes() {
            for src in &samples(u32::from(width)) {
                let inputs = format!(
                    "width {width} signed {signed} base {base} clamp {clamp} src {}",
                    hex_or_dash(src)
                );
                cases.push((inputs, probe(src, width, signed, base, clamp)));
            }
        }
        assert_eq!(crate::oracle::check(&oracle, "api", cases), 5312);
    }
}
