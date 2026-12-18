/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `StringConsumer::ParseIntegerBase` and `StringConsumer::SkipIntegerBase` from
//! `core/string_consumer.hpp` and `core/string_consumer.cpp`.

/// `IntegerResult::error_kind` of the "Cannot parse integer" diagnostic.
pub const INTEGER_INVALID: u8 = 1;
/// `IntegerResult::error_kind` of the "Integer out of range" diagnostic.
pub const INTEGER_OUT_OF_RANGE: u8 = 2;
/// `IntegerResult::error_kind` of the negative-hex "Integer out of range" diagnostic.
pub const INTEGER_NEGATIVE_HEX_OUT_OF_RANGE: u8 = 3;

/// Scalar parse result with byte spans for the original C++ diagnostic formatter.
///
/// Value bits are zero-extended from the requested integer width. Failure has zero matched
/// length/value; `error_kind` 1/2/3 means invalid, out-of-range, or negative-hex out-of-range.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntegerResult {
    /// Zero-extended parsed bits.
    pub value_bits: u64,
    /// Number of bytes consumed on success, or zero on failure.
    pub length: usize,
    /// Byte offset where the failing token starts.
    pub error_offset: usize,
    /// Byte length of the failing token.
    pub error_length: usize,
    /// Zero on success, or one of `INTEGER_INVALID` / `INTEGER_OUT_OF_RANGE` /
    /// `INTEGER_NEGATIVE_HEX_OUT_OF_RANGE`.
    pub error_kind: u8,
}

/// The value of one digit of `base`, as `std::from_chars` reads it.
fn digit(byte: u8, base: u8) -> Option<u64> {
    let value = match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => return None,
    };
    (value < base).then_some(u64::from(value))
}

/// `src.starts_with("0x") || src.starts_with("0X")`.
fn hexadecimal(src: &[u8]) -> bool {
    src.starts_with(b"0x") || src.starts_with(b"0X")
}

fn failure(kind: u8, offset: usize, length: usize) -> IntegerResult {
    IntegerResult {
        error_kind: kind,
        error_offset: offset,
        error_length: length,
        ..IntegerResult::default()
    }
}

/// `ParseIntegerBase<T>`, with `T` given as its `width` and signedness.
///
/// If `base == 0`, a `0x`/`0X` prefix selects hexadecimal and otherwise decimal. With `clamp`,
/// an out-of-range value clamps to the target bounds; negative values for unsigned results remain
/// invalid. Leading whitespace and unary plus are rejected.
#[must_use]
pub fn parse(src: &[u8], base: u8, width: u8, signed: bool, clamp: bool) -> IntegerResult {
    let mask = u64::MAX >> (64 - width);
    let signed_min = 1_u64 << (width - 1);
    if base == 0 {
        // Try positive hex
        if hexadecimal(src) {
            let mut result = parse(&src[2..], 16, width, signed, clamp);
            if result.length > 0 {
                result.length += 2;
            } else {
                result.error_offset += 2;
            }
            return result;
        }
        // Try negative hex
        if signed && src.starts_with(b"-") && hexadecimal(&src[1..]) {
            // The original first parses/clamps the corresponding UNSIGNED type.
            let mut result = parse(&src[3..], 16, width, false, clamp);
            if result.length == 0 {
                result.error_offset += 3;
                return result;
            }
            result.length += 3;
            result.value_bits = 0_u64.wrapping_sub(result.value_bits) & mask;
            // Narrowing follows negation (including C++ integer promotions for
            // 8/16 bits). Only a positive narrowed signed value is rejected.
            if result.value_bits > 0 && result.value_bits < signed_min {
                if !clamp {
                    return failure(INTEGER_NEGATIVE_HEX_OUT_OF_RANGE, 0, result.length);
                }
                result.value_bits = signed_min;
            }
            return result;
        }
        // Try decimal
        return parse(src, 10, width, signed, clamp);
    }

    let negative = signed && src.starts_with(b"-");
    let start = usize::from(negative);
    let limit = if signed {
        if negative { signed_min } else { signed_min - 1 }
    } else {
        mask
    };
    let mut pos = start;
    let mut value = 0_u64;
    let mut overflow = false;
    while let Some(next) = src.get(pos).and_then(|byte| digit(*byte, base)) {
        if !overflow {
            match value
                .checked_mul(u64::from(base))
                .and_then(|v| v.checked_add(next))
            {
                Some(next_value) if next_value <= limit => value = next_value,
                _ => overflow = true,
            }
        }
        pos += 1; // Overflow still consumes the complete digit run.
    }
    if pos == start {
        return failure(INTEGER_INVALID, 0, 0);
    }
    if overflow {
        if !clamp {
            return failure(INTEGER_OUT_OF_RANGE, 0, pos);
        }
        // The lowest value when negative, otherwise the maximum value.
        value = limit;
    }
    if negative {
        value = 0_u64.wrapping_sub(value) & mask;
    }
    IntegerResult {
        value_bits: value,
        length: pos,
        ..IntegerResult::default()
    }
}

/// `SkipIntegerBase`: skips an optional minus sign, base-0 hex prefix, and digits.
///
/// Returns the skipped byte length; callers validate `base` (0, 8, 10, or 16).
#[must_use]
pub fn skip(src: &[u8], mut base: u8) -> usize {
    let mut pos = usize::from(src.starts_with(b"-"));
    if base == 0 {
        // Only one prefix is read, as the original's boolean short-circuit ensures.
        if hexadecimal(&src[pos..]) {
            pos += 2;
            base = 16;
        } else {
            base = 10;
        }
    }
    if matches!(base, 8 | 10 | 16) {
        while src.get(pos).and_then(|byte| digit(*byte, base)).is_some() {
            pos += 1;
        }
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::{INTEGER_NEGATIVE_HEX_OUT_OF_RANGE, INTEGER_OUT_OF_RANGE, parse, skip};

    #[test]
    fn parses_auto_base_and_reports_clamping() {
        let hex = parse(b"0x2a rest", 0, 32, false, false);
        assert_eq!(hex.value_bits, 42);
        assert_eq!(hex.length, 4);
        assert_eq!(hex.error_kind, 0);

        let clamped = parse(b"300", 10, 8, false, true);
        assert_eq!(clamped.value_bits, 255);
        assert_eq!(clamped.error_kind, 0);

        let overflow = parse(b"300", 10, 8, false, false);
        assert_eq!(overflow.error_kind, INTEGER_OUT_OF_RANGE);

        let neg_hex = parse(b"-0x80000001", 0, 32, true, false);
        assert_eq!(neg_hex.error_kind, INTEGER_NEGATIVE_HEX_OUT_OF_RANGE);
        assert_eq!(skip(b"0x1f!", 0), 4);
    }
}
