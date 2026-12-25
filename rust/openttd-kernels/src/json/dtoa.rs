/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The text of a floating-point number, as `nlohmann::json` 3.11.3 writes it (`dump_float`,
//! `detail::to_chars` and `detail::dtoa_impl` of `3rdparty/nlohmann/json.hpp`).
//!
//! It chooses the digits with the Grisu2 algorithm of Florian Loitsch, "Printing
//! Floating-Point Numbers Quickly and Accurately with Integers", PLDI 2010. They always read
//! back as the same number, but about one number in 700 gets more digits than it needs, so no
//! shortest conversion, such as Rust's own, can stand in for it.
//!
//! # Licence
//!
//! The functions are ported from the library, whose licence is:
//!
//! MIT License
//!
//! Copyright (c) 2009 Florian Loitsch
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

/// `diyfp`: the number `f * 2^e`.
#[derive(Clone, Copy)]
struct DiyFp {
    f: u64,
    e: i32,
}

impl DiyFp {
    /// `x * y`. The result is rounded: only the upper 64 bits of the product are returned.
    const fn mul(self, y: Self) -> Self {
        let product = self.f as u128 * y.f as u128;
        Self {
            // Round, ties up.
            f: ((product + (1 << 63)) >> 64) as u64,
            e: self.e + y.e + 64,
        }
    }

    /// Normalize a number that is not 0, such that the significand is at least `2^63`.
    const fn normalize(self) -> Self {
        let shift = self.f.leading_zeros();
        Self {
            f: self.f << shift,
            e: self.e - shift.cast_signed(),
        }
    }

    /// Normalize such that the result has the exponent `target_exponent`, which is not above
    /// this one's by more than the significand's leading zero bits.
    const fn normalize_to(self, target_exponent: i32) -> Self {
        Self {
            f: self.f << (self.e - target_exponent),
            e: target_exponent,
        }
    }
}

/// `boundaries`: a number and the ends of the interval of the numbers that round to it, `minus`
/// with the exponent of `plus`.
struct Boundaries {
    w: DiyFp,
    minus: DiyFp,
    plus: DiyFp,
}

/// `compute_boundaries`: the normalized number of `value`, finite and positive, and its
/// boundaries.
const fn compute_boundaries(value: f64) -> Boundaries {
    // Convert the IEEE representation into a diyfp.
    //
    // If v is denormal:
    //      value = 0.F * 2^(1 - bias) = (          F) * 2^(1 - bias - (p-1))
    // If v is normalized:
    //      value = 1.F * 2^(E - bias) = (2^(p-1) + F) * 2^(E - bias - (p-1))
    const PRECISION: i32 = f64::MANTISSA_DIGITS.cast_signed(); // = p (includes the hidden bit)
    const BIAS: i32 = f64::MAX_EXP - 1 + (PRECISION - 1);
    const MIN_EXP: i32 = 1 - BIAS;
    const HIDDEN_BIT: u64 = 1 << (PRECISION - 1); // = 2^(p-1)

    let bits = value.to_bits();
    let exponent = (bits >> (PRECISION - 1)) as i32;
    let fraction = bits & (HIDDEN_BIT - 1);

    let is_denormal = exponent == 0;
    let v = if is_denormal {
        DiyFp {
            f: fraction,
            e: MIN_EXP,
        }
    } else {
        DiyFp {
            f: fraction + HIDDEN_BIT,
            e: exponent - BIAS,
        }
    };

    // Compute the boundaries m- and m+ of the floating-point value v = f * 2^e.
    //
    // Determine v- and v+, the floating-point predecessor and successor of v, respectively.
    //
    //      v- = v - 2^e        if f != 2^(p-1) or e == e_min                (A)
    //         = v - 2^(e-1)    if f == 2^(p-1) and e > e_min                (B)
    //
    //      v+ = v + 2^e
    //
    // Let m- = (v- + v) / 2 and m+ = (v + v+) / 2. All real numbers strictly between m- and m+
    // round to v, regardless of how the input rounding algorithm breaks ties.
    let lower_boundary_is_closer = fraction == 0 && exponent > 1;
    let m_plus = DiyFp {
        f: 2 * v.f + 1,
        e: v.e - 1,
    };
    let m_minus = if lower_boundary_is_closer {
        DiyFp {
            f: 4 * v.f - 1,
            e: v.e - 2, // (B)
        }
    } else {
        DiyFp {
            f: 2 * v.f - 1,
            e: v.e - 1, // (A)
        }
    };

    // Determine the normalized w+ = m+, and w- = m- such that e_(w-) = e_(w+).
    let plus = m_plus.normalize();
    Boundaries {
        w: v.normalize(),
        minus: m_minus.normalize_to(plus.e),
        plus,
    }
}

/// `kAlpha`: the smallest exponent of a scaled number. Its negative is at most 60, so that
/// multiplying the fractional part by 10 does not overflow. The largest is -32, `kGamma`, so
/// that the integral part fits into 32 bits.
const ALPHA: i32 = -60;

/// `kCachedPowersMinDecExp`: the decimal exponent of the first cached power.
const CACHED_POWERS_MIN_DEC_EXP: i32 = -300;
/// `kCachedPowersDecStep`: the difference of the decimal exponents of adjacent cached powers.
const CACHED_POWERS_DEC_STEP: i32 = 8;

/// `kCachedPowers`: normalized powers of ten, each with its decimal exponent.
#[rustfmt::skip]
const CACHED_POWERS: [(DiyFp, i32); 79] = [
    (DiyFp { f: 0xAB70_FE17_C79A_C6CA, e: -1060 }, -300),
    (DiyFp { f: 0xFF77_B1FC_BEBC_DC4F, e: -1034 }, -292),
    (DiyFp { f: 0xBE56_91EF_416B_D60C, e: -1007 }, -284),
    (DiyFp { f: 0x8DD0_1FAD_907F_FC3C, e: -980 }, -276),
    (DiyFp { f: 0xD351_5C28_3155_9A83, e: -954 }, -268),
    (DiyFp { f: 0x9D71_AC8F_ADA6_C9B5, e: -927 }, -260),
    (DiyFp { f: 0xEA9C_2277_23EE_8BCB, e: -901 }, -252),
    (DiyFp { f: 0xAECC_4991_4078_536D, e: -874 }, -244),
    (DiyFp { f: 0x823C_1279_5DB6_CE57, e: -847 }, -236),
    (DiyFp { f: 0xC210_9436_4DFB_5637, e: -821 }, -228),
    (DiyFp { f: 0x9096_EA6F_3848_984F, e: -794 }, -220),
    (DiyFp { f: 0xD774_85CB_2582_3AC7, e: -768 }, -212),
    (DiyFp { f: 0xA086_CFCD_97BF_97F4, e: -741 }, -204),
    (DiyFp { f: 0xEF34_0A98_172A_ACE5, e: -715 }, -196),
    (DiyFp { f: 0xB238_67FB_2A35_B28E, e: -688 }, -188),
    (DiyFp { f: 0x84C8_D4DF_D2C6_3F3B, e: -661 }, -180),
    (DiyFp { f: 0xC5DD_4427_1AD3_CDBA, e: -635 }, -172),
    (DiyFp { f: 0x936B_9FCE_BB25_C996, e: -608 }, -164),
    (DiyFp { f: 0xDBAC_6C24_7D62_A584, e: -582 }, -156),
    (DiyFp { f: 0xA3AB_6658_0D5F_DAF6, e: -555 }, -148),
    (DiyFp { f: 0xF3E2_F893_DEC3_F126, e: -529 }, -140),
    (DiyFp { f: 0xB5B5_ADA8_AAFF_80B8, e: -502 }, -132),
    (DiyFp { f: 0x8762_5F05_6C7C_4A8B, e: -475 }, -124),
    (DiyFp { f: 0xC9BC_FF60_34C1_3053, e: -449 }, -116),
    (DiyFp { f: 0x964E_858C_91BA_2655, e: -422 }, -108),
    (DiyFp { f: 0xDFF9_7724_7029_7EBD, e: -396 }, -100),
    (DiyFp { f: 0xA6DF_BD9F_B8E5_B88F, e: -369 }, -92),
    (DiyFp { f: 0xF8A9_5FCF_8874_7D94, e: -343 }, -84),
    (DiyFp { f: 0xB944_7093_8FA8_9BCF, e: -316 }, -76),
    (DiyFp { f: 0x8A08_F0F8_BF0F_156B, e: -289 }, -68),
    (DiyFp { f: 0xCDB0_2555_6531_31B6, e: -263 }, -60),
    (DiyFp { f: 0x993F_E2C6_D07B_7FAC, e: -236 }, -52),
    (DiyFp { f: 0xE45C_10C4_2A2B_3B06, e: -210 }, -44),
    (DiyFp { f: 0xAA24_2499_6973_92D3, e: -183 }, -36),
    (DiyFp { f: 0xFD87_B5F2_8300_CA0E, e: -157 }, -28),
    (DiyFp { f: 0xBCE5_0864_9211_1AEB, e: -130 }, -20),
    (DiyFp { f: 0x8CBC_CC09_6F50_88CC, e: -103 }, -12),
    (DiyFp { f: 0xD1B7_1758_E219_652C, e: -77 }, -4),
    (DiyFp { f: 0x9C40_0000_0000_0000, e: -50 }, 4),
    (DiyFp { f: 0xE8D4_A510_0000_0000, e: -24 }, 12),
    (DiyFp { f: 0xAD78_EBC5_AC62_0000, e: 3 }, 20),
    (DiyFp { f: 0x813F_3978_F894_0984, e: 30 }, 28),
    (DiyFp { f: 0xC097_CE7B_C907_15B3, e: 56 }, 36),
    (DiyFp { f: 0x8F7E_32CE_7BEA_5C70, e: 83 }, 44),
    (DiyFp { f: 0xD5D2_38A4_ABE9_8068, e: 109 }, 52),
    (DiyFp { f: 0x9F4F_2726_179A_2245, e: 136 }, 60),
    (DiyFp { f: 0xED63_A231_D4C4_FB27, e: 162 }, 68),
    (DiyFp { f: 0xB0DE_6538_8CC8_ADA8, e: 189 }, 76),
    (DiyFp { f: 0x83C7_088E_1AAB_65DB, e: 216 }, 84),
    (DiyFp { f: 0xC45D_1DF9_4271_1D9A, e: 242 }, 92),
    (DiyFp { f: 0x924D_692C_A61B_E758, e: 269 }, 100),
    (DiyFp { f: 0xDA01_EE64_1A70_8DEA, e: 295 }, 108),
    (DiyFp { f: 0xA26D_A399_9AEF_774A, e: 322 }, 116),
    (DiyFp { f: 0xF209_787B_B47D_6B85, e: 348 }, 124),
    (DiyFp { f: 0xB454_E4A1_79DD_1877, e: 375 }, 132),
    (DiyFp { f: 0x865B_8692_5B9B_C5C2, e: 402 }, 140),
    (DiyFp { f: 0xC835_53C5_C896_5D3D, e: 428 }, 148),
    (DiyFp { f: 0x952A_B45C_FA97_A0B3, e: 455 }, 156),
    (DiyFp { f: 0xDE46_9FBD_99A0_5FE3, e: 481 }, 164),
    (DiyFp { f: 0xA59B_C234_DB39_8C25, e: 508 }, 172),
    (DiyFp { f: 0xF6C6_9A72_A398_9F5C, e: 534 }, 180),
    (DiyFp { f: 0xB7DC_BF53_54E9_BECE, e: 561 }, 188),
    (DiyFp { f: 0x88FC_F317_F222_41E2, e: 588 }, 196),
    (DiyFp { f: 0xCC20_CE9B_D35C_78A5, e: 614 }, 204),
    (DiyFp { f: 0x9816_5AF3_7B21_53DF, e: 641 }, 212),
    (DiyFp { f: 0xE2A0_B5DC_971F_303A, e: 667 }, 220),
    (DiyFp { f: 0xA8D9_D153_5CE3_B396, e: 694 }, 228),
    (DiyFp { f: 0xFB9B_7CD9_A4A7_443C, e: 720 }, 236),
    (DiyFp { f: 0xBB76_4C4C_A7A4_4410, e: 747 }, 244),
    (DiyFp { f: 0x8BAB_8EEF_B640_9C1A, e: 774 }, 252),
    (DiyFp { f: 0xD01F_EF10_A657_842C, e: 800 }, 260),
    (DiyFp { f: 0x9B10_A4E5_E991_3129, e: 827 }, 268),
    (DiyFp { f: 0xE710_9BFB_A19C_0C9D, e: 853 }, 276),
    (DiyFp { f: 0xAC28_20D9_623B_F429, e: 880 }, 284),
    (DiyFp { f: 0x8044_4B5E_7AA7_CF85, e: 907 }, 292),
    (DiyFp { f: 0xBF21_E440_03AC_DD2D, e: 933 }, 300),
    (DiyFp { f: 0x8E67_9C2F_5E44_FF8F, e: 960 }, 308),
    (DiyFp { f: 0xD433_179D_9C8C_B841, e: 986 }, 316),
    (DiyFp { f: 0x9E19_DB92_B4E3_1BA9, e: 1013 }, 324),
];

/// `get_cached_power_for_binary_exponent`: for a normalized number with the exponent `e`, the
/// cached power of ten that scales it to an exponent between `ALPHA` and -32, and that power's
/// decimal exponent.
const fn get_cached_power_for_binary_exponent(e: i32) -> (DiyFp, i32) {
    // This computation gives exactly the same results for k as
    //      k = ceil((kAlpha - e - 1) * 0.30102999566398114)
    // for |e| <= 1500, but doesn't require floating-point operations.
    // NB: log_10(2) ~= 78913 / 2^18
    let f = ALPHA - e - 1;
    let k = (f * 78913) / (1 << 18) + (f > 0) as i32;

    let index =
        (-CACHED_POWERS_MIN_DEC_EXP + k + (CACHED_POWERS_DEC_STEP - 1)) / CACHED_POWERS_DEC_STEP;
    CACHED_POWERS[index.cast_unsigned() as usize]
}

/// `grisu2_round`: decrement the last of the digits by `ten_k`, one unit of it, while this takes
/// them closer to the number. The digits are `rest` below the upper boundary, the number is
/// `dist` and the lower boundary `delta` below it.
fn grisu2_round(digits: &mut [u8], dist: u64, delta: u64, mut rest: u64, ten_k: u64) {
    let Some(last) = digits.last_mut() else {
        return;
    };
    // The tests are written in this order to avoid overflow in unsigned integer arithmetic.
    while rest < dist
        && delta - rest >= ten_k
        && (rest + ten_k < dist || dist - rest > rest + ten_k - dist)
    {
        *last -= 1;
        rest += ten_k;
    }
}

/// `grisu2_digit_gen`: the digits of a number `V = digits * 10^decimal_exponent` between the
/// boundaries `m_minus` and `m_plus`, which share the exponent of `w`. The digits of `m_plus`
/// are generated from left to right, up to the first `V` in that interval.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a digit, and an integral part that the scaling keeps below 2^32"
)]
fn grisu2_digit_gen(
    digits: &mut Vec<u8>,
    decimal_exponent: &mut i32,
    m_minus: DiyFp,
    w: DiyFp,
    m_plus: DiyFp,
) {
    let mut delta = m_plus.f - m_minus.f; // (significand of (M+ - M-), implicit exponent is e)
    let mut dist = m_plus.f - w.f; // (significand of (M+ - w ), implicit exponent is e)

    // Split M+ = f * 2^e into two parts p1 and p2 (note: e < 0):
    //
    //      M+ = f * 2^e
    //         = ((f div 2^-e) * 2^-e + (f mod 2^-e)) * 2^e
    //         = p1 + p2 * 2^e
    let shift = -m_plus.e;
    let one: u64 = 1 << shift;
    let mut p1 = (m_plus.f >> shift) as u32; // Since -e >= 32, p1 fits into a 32-bit int.
    let mut p2 = m_plus.f & (one - 1);

    // 1)
    //
    // Generate the digits of the integral part p1 = d[n-1]...d[1]d[0], but stop as soon as
    //
    //      rest * 2^e = (d[n-1]...d[0] * 2^-e + p2) * 2^e <= delta * 2^e
    let mut n = p1.ilog10() + 1;
    while n > 0 {
        // Invariants:
        //      M+ = digits * 10^n + (p1 + p2 * 2^e)    (digits = 0 at first)
        //      10^(n-1) <= p1 < 10^n at first, and p1 < 10^n later
        n -= 1;
        let pow10 = 10_u32.pow(n);
        digits.push(b'0' + (p1 / pow10) as u8);
        p1 %= pow10;

        // Now check if enough digits have been generated. Since rest and delta share the same
        // exponent e, it suffices to compare the significands.
        let rest = (u64::from(p1) << shift) + p2;
        if rest <= delta {
            // V = digits * 10^n, with M- <= V <= M+.
            *decimal_exponent += n.cast_signed();

            // We may now just stop. But instead look if the digits could be decremented to bring
            // V closer to w. 10^n is now 1 ulp in the decimal representation V.
            grisu2_round(digits, dist, delta, rest, u64::from(pow10) << shift);
            return;
        }
    }

    // 2)
    //
    // The digits of the integral part have been generated:
    //
    //      M+ = digits + p2 * 2^e
    //
    // Now generate the digits of the fractional part p2 * 2^e. No decimal point is generated:
    // the exponent is adjusted instead. Stop as soon as the remainder is within delta.
    loop {
        p2 *= 10;
        digits.push(b'0' + (p2 >> shift) as u8); // d = (10 * p2) div 2^-e
        p2 &= one - 1; // r = (10 * p2) mod 2^-e
        *decimal_exponent -= 1;

        // Check if enough digits have been generated.
        //
        //      10^-m * p2 * 2^e <= delta * 2^e
        //                    p2 <= 10^m * delta
        delta *= 10;
        dist *= 10;
        if p2 <= delta {
            break;
        }
    }

    // V = digits * 10^-m, with M- <= V <= M+. Since delta and dist are now scaled by 10^m, 1 ulp
    // in the decimal representation, 10^-m, is scaled the same way.
    grisu2_round(digits, dist, delta, p2, one);
}

/// `grisu2`: the digits of `value`, finite and positive, and the power of ten to multiply them
/// by.
fn grisu2(value: f64) -> (Vec<u8>, i32) {
    let boundaries = compute_boundaries(value);

    // First scale v (and m- and m+) such that the exponent is in the range [alpha, gamma].
    let (c_minus_k, k) = get_cached_power_for_binary_exponent(boundaries.plus.e);
    let w = boundaries.w.mul(c_minus_k);
    let w_minus = boundaries.minus.mul(c_minus_k);
    let w_plus = boundaries.plus.mul(c_minus_k);

    // The product is rounded and c_minus_k is approximated too. w, w- and w+ are now off by a
    // small amount. In fact:
    //
    //      w - v * 10^k < 1 ulp
    //
    // To account for this inaccuracy, add resp. subtract 1 ulp. Now any number in [M-, M+]
    // (bounds included) will round to w when input, regardless of how the input rounding
    // algorithm breaks ties.
    //
    // And digit_gen generates the shortest possible such number in [M-, M+]. Note that this does
    // not mean that Grisu2 always generates the shortest possible number in the interval
    // (m-, m+).
    let m_minus = DiyFp {
        f: w_minus.f + 1,
        ..w_minus
    };
    let m_plus = DiyFp {
        f: w_plus.f - 1,
        ..w_plus
    };

    let mut digits = Vec::with_capacity(17);
    let mut decimal_exponent = -k;
    grisu2_digit_gen(&mut digits, &mut decimal_exponent, m_minus, w, m_plus);
    (digits, decimal_exponent)
}

/// `format_buffer`: write `digits * 10^decimal_exponent` like `printf("%.*g")`: in fixed-point
/// notation from `10^-5` up to `10^15`, and otherwise in exponential notation.
fn format_buffer(out: &mut Vec<u8>, digits: &[u8], decimal_exponent: i32) {
    /// `kMinExp`.
    const MIN_EXP: i32 = -4;
    /// `kMaxExp`: `digits10`, to increase compatibility with version 2.
    const MAX_EXP: i32 = f64::DIGITS.cast_signed();

    // k is the number of decimal digits, and n is the position of the decimal point relative to
    // their start.
    let k = digits.len();
    let n = decimal_exponent + i32::try_from(k).unwrap_or(i32::MAX);

    if (MIN_EXP + 1..=0).contains(&n) {
        // 0.[000]digits
        out.extend_from_slice(b"0.");
        out.resize(out.len() + n.unsigned_abs() as usize, b'0');
        out.extend_from_slice(digits);
    } else if (1..=MAX_EXP).contains(&n) {
        let n = n.unsigned_abs() as usize;
        if k <= n {
            // digits[000], and make it look like a floating-point number (#362, #378)
            out.extend_from_slice(digits);
            out.resize(out.len() + (n - k), b'0');
            out.extend_from_slice(b".0");
        } else {
            // dig.its
            out.extend_from_slice(&digits[..n]);
            out.push(b'.');
            out.extend_from_slice(&digits[n..]);
        }
    } else {
        // d[.igits]e+123, always with at least two digits in the exponent. This is for
        // compatibility with printf("%g").
        out.push(digits[0]);
        if k > 1 {
            out.push(b'.');
            out.extend_from_slice(&digits[1..]);
        }
        out.extend_from_slice(format!("e{:+03}", n - 1).as_bytes());
    }
}

/// `serializer::dump_float`: write the text of `value`.
pub(super) fn dump_float(out: &mut Vec<u8>, value: f64) {
    if !value.is_finite() {
        out.extend_from_slice(b"null");
        return;
    }
    // The sign bit, since it works for -0.
    if value.is_sign_negative() {
        out.push(b'-');
    }
    if value == 0.0 {
        out.extend_from_slice(b"0.0");
        return;
    }
    let (digits, decimal_exponent) = grisu2(value.abs());
    format_buffer(out, &digits, decimal_exponent);
}
