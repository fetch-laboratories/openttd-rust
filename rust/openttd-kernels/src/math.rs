/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/math_func.hpp` and `core/math_func.cpp` integer functions: interval tests, rounded
//! division, the rounded square root and width-aware `SoftClamp`.

use crate::services_assert::{native_assert, native_check};

/// `PowerOfTen`: computes ten to the given power.
pub(crate) fn power_of_ten(power: i32) -> u64 {
    native_assert!((0..=20).contains(&power)); /* digits in uint64_t */
    let mut result: u64 = 1;
    for _ in 0..power {
        result = result.wrapping_mul(10);
    }
    result
}

/// `IsInsideMM`: checks if a value is in an interval. Returns true if a value is in the
/// interval of `[min, max)`.
#[must_use]
pub const fn is_inside_mm(x: usize, min: usize, max: usize) -> bool {
    x.wrapping_sub(min) < max.wrapping_sub(min)
}

/// `IsInsideBS`: checks if a value is between a window started at some base point.
/// Returns true if `x` is in the interval of `[base, base + size)`.
#[must_use]
pub const fn is_inside_bs(x: usize, base: usize, size: usize) -> bool {
    x.wrapping_sub(base) < size
}

/// `Delta`: returns the absolute value of (scalar) variable, for each type the original
/// instantiates (`uint` and `int`).
#[inline]
pub(crate) fn delta<T: Copy + PartialOrd + std::ops::Sub<Output = T>>(a: T, b: T) -> T {
    if a < b { b - a } else { a - b }
}

/// `RoundDivSU`: computes round(a / b) for signed a and unsigned b; the quotient, rounded to
/// nearest. The sum wraps, as in the original's build, where a player can type a number so large.
#[must_use]
pub const fn round_div_su(a: i32, b: u32) -> i32 {
    if a > 0 {
        /* 0.5 is rounded to 1 */
        a.wrapping_add(b.cast_signed() / 2) / b.cast_signed()
    } else {
        /* -0.5 is rounded to 0 */
        a.wrapping_sub((b.cast_signed() - 1) / 2) / b.cast_signed()
    }
}

/// `Align`: return the smallest multiple of `n` equal or greater than `x`. `n` must be a
/// power of 2; the addition wraps as the original's `size_t` arithmetic does.
pub(crate) const fn align(x: usize, n: usize) -> usize {
    let n = n - 1;
    x.wrapping_add(n) & !n
}

/// `CeilDiv`: computes ceil(a / b) for non-negative a and b. The addition wraps as the
/// original's `uint` arithmetic does.
#[must_use]
pub const fn ceil_div(a: u32, b: u32) -> u32 {
    a.wrapping_add(b).wrapping_sub(1) / b
}

/// `Ceil`: computes ceil(a / b) * b for non-negative a and b, wrapping as the original's `uint`
/// arithmetic does.
#[must_use]
pub const fn ceil(a: u32, b: u32) -> u32 {
    ceil_div(a, b).wrapping_mul(b)
}

/// `std::lcm` of two `uint`s: their least common multiple, which is 0 if one of them is 0.
#[must_use]
pub const fn lcm(m: u32, n: u32) -> u32 {
    if m == 0 || n == 0 {
        return 0;
    }
    let (mut divisor, mut rest) = (m, n);
    while rest != 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    (m / divisor).wrapping_mul(n)
}

/// `DivideApprox`: deterministic approximate division.
///
/// Cancels out division errors stemming from the integer nature of the division over multiple runs.
/// Returns a/b or (a/b)+1. The arithmetic
/// wraps, as that of `int` does in the original's build.
#[must_use]
pub const fn divide_approx(a: i32, b: i32) -> i32 {
    let random_like = a
        .wrapping_add(b)
        .wrapping_mul(a.wrapping_sub(b))
        .wrapping_rem(b);

    let remainder = a.wrapping_rem(b);

    let mut ret = a.wrapping_div(b);
    if random_like.wrapping_abs() < remainder.wrapping_abs() {
        ret = ret.wrapping_add(if (a < 0) == (b < 0) { 1 } else { -1 });
    }

    ret
}

/// `ToPercent8`: converts a "fract" value 0..255 to "percent" value 0..100. `i` is the value
/// to convert, range 0..255; returns a value in range 0..100.
#[must_use]
pub fn to_percent8(i: u32) -> u32 {
    native_assert!(i < 256);
    (i * 101) >> 8
}

/// `ToPercent16`: converts a "fract" value 0..65535 to "percent" value 0..100. `i` is the
/// value to convert, range 0..65535; returns a value in range 0..100.
#[must_use]
pub fn to_percent16(i: u32) -> u32 {
    native_assert!(i < 65536);
    (i * 101) >> 16
}

/// `std::max_element`: the index of the first greatest element of a non-empty array, where
/// `Iterator::max_by_key` returns the last.
pub(crate) fn max_element<T: PartialOrd>(values: &[T]) -> usize {
    let mut best = 0;
    for (i, value) in values.iter().enumerate().skip(1) {
        if *value > values[best] {
            best = i;
        }
    }
    best
}

/// `Clamp`: clamp a value between an interval. Returns `min` when the value is at or below
/// it, `max` when at or above it, otherwise the value. The `int` overload is `T = i32`.
#[must_use]
pub fn clamp<T: Ord + Copy>(a: T, min: T, max: T) -> T {
    native_check!(min <= max);
    if a <= min {
        return min;
    }
    if a >= max {
        return max;
    }
    a
}

/// `ClampU`: clamp an unsigned integer between an interval. Returns `min` when the value
/// is at or below it, `max` when at or above it, otherwise the value.
#[must_use]
pub fn clamp_u(a: u32, min: u32, max: u32) -> u32 {
    native_check!(min <= max);
    if a <= min {
        return min;
    }
    if a >= max {
        return max;
    }
    a
}

/// `ClampTo<uint8_t>`: clamp the given value down to lie within the `uint8_t` range.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ClampTo's static_cast<To> of the clamped value"
)]
#[must_use]
pub fn clamp_to_u8(a: i64) -> u8 {
    a.clamp(0, i64::from(u8::MAX)) as u8
}

/// `ClampTo<uint16_t>`: clamp the given value down to lie within the `uint16_t` range.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ClampTo's static_cast<To> of the clamped value"
)]
#[must_use]
pub fn clamp_to_u16(a: i64) -> u16 {
    a.clamp(0, i64::from(u16::MAX)) as u16
}

/// `ClampTo<uint16_t>` of an unsigned 64-bit value: clamp it down to lie within the
/// `uint16_t` range.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ClampTo's static_cast<To> of the clamped value"
)]
#[must_use]
pub fn clamp_to_u16_u64(a: u64) -> u16 {
    a.min(u64::from(u16::MAX)) as u16
}

/// `ClampTo<int32_t>` of a signed 64-bit value: clamp it down to lie within the `int32_t`
/// range.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ClampTo's static_cast<To> of the clamped value"
)]
#[must_use]
pub fn clamp_to_i32(a: i64) -> i32 {
    a.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// `ClampTo<uint32_t>` of an unsigned 64-bit value: clamp it down to lie within the
/// `uint32_t` range.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ClampTo's static_cast<To> of the clamped value"
)]
#[must_use]
pub fn clamp_to_u32(a: u64) -> u32 {
    a.min(u64::from(u32::MAX)) as u32
}

/// The value mask of a `width`-bit integer, for the template's integer types: `width` is
/// 8, 16, 32 or 64.
fn mask(width: u8) -> u64 {
    u64::MAX >> (64 - width)
}

/// The two's-complement value of the low `width` bits.
fn signed_value(bits: u64, width: u8) -> i128 {
    let value = i128::from(bits & mask(width));
    if bits & (1_u64 << (width - 1)) != 0 {
        value - (1_i128 << width)
    } else {
        value
    }
}

/// `IntSqrt`: compute the integer square root of the radicand `num`. Returns the rounded
/// integer square root.
/// Algorithm taken from <http://en.wikipedia.org/wiki/Methods_of_computing_square_roots>.
pub fn int_sqrt(mut num: u32) -> u32 {
    let mut res = 0;
    // Second to top bit number.
    let mut bit = 1_u32 << 30;
    // 'bit' starts at the highest power of four <= the argument.
    while bit > num {
        bit >>= 2;
    }
    while bit != 0 {
        if num >= res + bit {
            num -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    // Arithmetic rounding to nearest integer.
    res + u32::from(num > res)
}

/// `SoftClamp`: clamp a value between an interval.
///
/// This function returns a value which is between the given interval of min and max. If the
/// given value is in this interval the value itself is returned otherwise the border of the
/// interval is returned, according which side of the interval was 'left'. If the min value
/// is greater than the max, return value is the average of the min and max.
///
/// The template's integer type is given as its `width`, 8, 16, 32 or 64, and signedness;
/// values travel as their bit patterns.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "SoftClamp's promotion of narrow operands to int and the narrowing of its result"
)]
pub fn soft_clamp(value: u64, min: u64, max: u64, width: u8, is_signed: bool) -> u64 {
    let narrow_mask = mask(width);
    let min_bits = min & narrow_mask;
    let max_bits = max & narrow_mask;
    let interpret = |bits| {
        if is_signed {
            signed_value(bits, width)
        } else {
            i128::from(bits & narrow_mask)
        }
    };
    let low = interpret(min);
    let high = interpret(max);
    if low > high {
        if is_signed && width < 32 {
            // U(min) and signed max both promote to int. This subtraction is
            // NOT a narrow unsigned subtraction, even when min was negative.
            let distance = min_bits as i32 - high as i32;
            // The int result narrows to the type.
            return u64::from((low as i32 - distance / 2) as u32) & narrow_mask;
        }
        let distance = min_bits.wrapping_sub(max_bits) & narrow_mask;
        return min_bits.wrapping_sub(distance / 2) & narrow_mask;
    }
    let current = interpret(value);
    if current <= low {
        min_bits
    } else if current >= high {
        max_bits
    } else {
        value & narrow_mask
    }
}

/// [`soft_clamp`] of `int`s.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the low 32 bits are the int that SoftClamp returns"
)]
#[must_use]
pub fn soft_clamp_int(value: i32, min: i32, max: i32) -> i32 {
    let bits = |value: i32| value.cast_unsigned().into();
    (soft_clamp(bits(value), bits(min), bits(max), 32, true) as u32).cast_signed()
}

/// `IntSqrt` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_int_sqrt(value: u32) -> u32 {
    int_sqrt(value)
}

/// `SoftClamp` for C++, on the bits of a `width`-bit integer (8, 16, 32 or 64) that `is_signed` (0 or 1) says
/// is signed.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_soft_clamp(
    value: u64,
    min: u64,
    max: u64,
    width: u8,
    is_signed: u8,
) -> u64 {
    soft_clamp(value, min, max, width, is_signed != 0)
}

#[cfg(test)]
mod comparison_tests {
    //! Original-only `math-comparison.cpp` observations (#736 U); see the oracle header.
    use super::{int_sqrt, soft_clamp};
    use crate::oracle;

    const ORACLE: &str = include_str!("math/comparison-oracle.txt");

    /// The candidate `SoftClamp<T>` facade: `static_cast<uint64_t>` arguments, then the
    /// narrow result converted to `T` and emitted as `static_cast<uint64_t>`.
    fn soft(value: i128, min: i128, max: i128, width: u8, is_signed: bool) -> u64 {
        let bits = |v: i128| {
            v.to_le_bytes()[..8]
                .iter()
                .rev()
                .fold(0_u64, |a, &b| a << 8 | u64::from(b))
        };
        let result = soft_clamp(bits(value), bits(min), bits(max), width, is_signed);
        if is_signed && width < 64 && result >> (width - 1) & 1 != 0 {
            result | u64::MAX << width
        } else {
            result
        }
    }

    #[test]
    fn int_sqrt_and_soft_clamp_match_original() {
        let o = oracle::parse(ORACLE);
        let route = [
            ("IntSqrt(25)", u64::from(int_sqrt(25))),
            (
                "SoftClamp<int>(0, 1500, 1000)",
                soft(0, 1500, 1000, 32, true),
            ),
        ];
        oracle::check(
            &o,
            "route",
            route.map(|(i, v)| (i.to_owned(), v.to_string())),
        );

        let roots = (0..=65535_u64).flat_map(|k| {
            let square = k * k;
            [square, square + k, square + k + 1, square.saturating_sub(1)]
        });
        let roots: Vec<u64> = roots
            .map(|v| u64::from(int_sqrt(u32::try_from(v).expect("every probe value fits"))))
            .collect();
        oracle::check_rows(&o, "roots", [("k in 0..=65535".to_owned(), roots, 4)]);
        let max = u64::from(int_sqrt(u32::MAX));
        oracle::check(&o, "root-max", [("UINT32_MAX".to_owned(), max.to_string())]);

        let mut rows = Vec::new();
        for (width, is_signed) in [8, 16, 32, 64]
            .into_iter()
            .flat_map(|w| [(w, true), (w, false)])
        {
            let (low, high) = if is_signed {
                (-(1_i128 << (width - 1)), (1_i128 << (width - 1)) - 1)
            } else {
                (0, (1_i128 << width) - 1)
            };
            // T(-3), T(-1) wrap for unsigned types, exactly as the probe's casts.
            let wrap = |v: i128| {
                if is_signed {
                    v
                } else {
                    v.rem_euclid(1 << width)
                }
            };
            let bounds = [low, low + 1, -3, -1, 0, 1, 3, high - 1, high].map(wrap);
            for min in bounds {
                for max in bounds {
                    let row = bounds.map(|value| soft(value, min, max, width, is_signed));
                    let inputs = format!("width {width} signed {is_signed} min {min} max {max}");
                    rows.push((inputs, row.to_vec(), 1));
                }
            }
        }
        oracle::check_rows(&o, "soft", rows);

        // The bounded narrow signed promotion corner: every int8 max below min.
        let narrow = (-127..=127_i128).map(|min| {
            let row = (-128..min).map(|max| soft(0, min, max, 8, true)).collect();
            (format!("SoftClamp<int8_t>(0, {min}, max < min)"), row, 2)
        });
        oracle::check_rows(&o, "narrow", narrow);
    }
}

#[cfg(test)]
mod divide_approx_tests {
    use super::divide_approx;

    /// The checks of the original's `tests/math_func.cpp`.
    #[test]
    fn divide_approx_rounds_as_the_original() {
        assert_eq!(divide_approx(-5, 2), -2);
        assert_eq!(divide_approx(-5, -2), 2);
        assert_eq!(divide_approx(-66, 80), -1);

        assert_eq!(divide_approx(5, 2), 2);
        assert_eq!(divide_approx(80, 30), 3);
        assert_eq!(divide_approx(8, 3), 3);
        assert_eq!(divide_approx(3, 8), 0);
    }
}

#[cfg(test)]
mod clamp_to_tests {
    /// `ClampTo<int32_t>` keeps both bounds and clamps one past each.
    #[test]
    fn clamp_to_i32_saturates_at_the_int32_bounds() {
        let min = i64::from(i32::MIN);
        let max = i64::from(i32::MAX);
        assert_eq!(super::clamp_to_i32(min), i32::MIN);
        assert_eq!(super::clamp_to_i32(max), i32::MAX);
        assert_eq!(super::clamp_to_i32(min - 1), i32::MIN);
        assert_eq!(super::clamp_to_i32(max + 1), i32::MAX);
    }

    /// `ClampTo<uint16_t>` keeps both bounds and clamps past each.
    #[test]
    fn clamp_to_u16_saturates_at_the_u16_bounds() {
        let max = i64::from(u16::MAX);
        assert_eq!(super::clamp_to_u16(-1), 0);
        assert_eq!(super::clamp_to_u16(0), 0);
        assert_eq!(super::clamp_to_u16(max), u16::MAX);
        assert_eq!(super::clamp_to_u16(max + 1), u16::MAX);
        assert_eq!(super::clamp_to_u16_u64(0), 0);
        assert_eq!(super::clamp_to_u16_u64(u64::from(u16::MAX)), u16::MAX);
        assert_eq!(super::clamp_to_u16_u64(u64::from(u16::MAX) + 1), u16::MAX);
    }
}
