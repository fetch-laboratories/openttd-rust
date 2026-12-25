/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Numbers, dates, currency and plural forms of `strings.cpp`.

use super::{format_with, put_utf8};
use crate::control_codes::{SCC_POP_COLOUR, SCC_PUSH_COLOUR, SCC_RED};
use crate::currency::{CurrencySpecRef, get_currency};
use crate::error_func::terminate;
use crate::industrytype::NativeVec;
use crate::math::power_of_ten;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_game;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::{self, Integer};
use crate::table::strings::{
    STR_CURRENCY_SHORT_GIGA, STR_CURRENCY_SHORT_KILO, STR_CURRENCY_SHORT_MEGA,
    STR_CURRENCY_SHORT_TERA, STR_DAY_NUMBER_1ST, STR_FORMAT_DATE_LONG, STR_FORMAT_DATE_SHORT,
    STR_MONTH_ABBREV_JAN, STR_MONTH_JAN, STR_NULL,
};
use crate::timer_game_calendar::{CalendarDate, YearMonthDay, convert_date_to_ymd};
use openttd_core::string_type::NBSP;
use std::cell::Cell;
use std::io::Write;

/// A text of the settings or of a currency.
#[expect(
    unsafe_code,
    reason = "reads a live text in place (the parent module's contract)"
)]
fn text<'a>(span: ByteSpan) -> &'a [u8] {
    // SAFETY: The parent module's contract: no setting and no currency changes while a string is
    // formatted, and no caller keeps the borrow past its own use.
    unsafe { span.bytes() }
}

/// The text of a separator setting, until the setting changes.
#[expect(
    unsafe_code,
    reason = "views a setting's text in place (the settings' contract)"
)]
fn setting_text(setting: &Cell<NativeVec<u8>>) -> ByteSpan {
    // SAFETY: The contract of `settings_type.rs`: the borrow ends with the statement.
    ByteSpan::of(unsafe { &*setting.as_ptr() }.as_slice())
}

/// The separator of the settings, or without one that of the language pack.
fn separator(setting: ByteSpan, language: &'static [u8]) -> &'static [u8] {
    if setting.size == 0 {
        until_zero(language)
    } else {
        text(setting)
    }
}

/// The `std::string_view` of a `char` array.
fn until_zero(text: &[u8]) -> &[u8] {
    text.split(|&byte| byte == 0).next().unwrap_or(text)
}

/// The header of the loaded pack.
#[expect(
    unsafe_code,
    reason = "borrows the loaded pack (the parent module's contract)"
)]
fn header() -> &'static crate::language::LanguagePackHeader {
    // SAFETY: The parent module's contract: the pack does not change while a string is formatted,
    // and no caller keeps the borrow past its own use.
    &unsafe { crate::language::langpack() }.header
}

/// `GetDecimalSeparator`.
fn get_decimal_separator() -> &'static [u8] {
    separator(
        setting_text(&settings_game().locale.digit_decimal_separator),
        &header().digit_decimal_separator,
    )
}

/// `write!` to the string, which cannot fail.
macro_rules! put {
    ($builder:expr, $($arg:tt)+) => {
        write!($builder, $($arg)+).expect("writing to a vector does not fail")
    };
}

/// `FormatNumber`: format a number into a string. `separator` is the thousands-separator to use.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's narrowing of a single digit to char"
)]
fn format_number(builder: &mut Vec<u8>, number: i64, separator: &[u8]) {
    const MAX_DIGITS: u32 = 20;
    const THOUSANDS_OFFSET: u32 = (MAX_DIGITS - 1) % 3;
    let mut divisor: u64 = 10_000_000_000_000_000_000;

    if number < 0 {
        builder.push(b'-');
    }

    let mut num = number.unsigned_abs();
    let mut tot = 0;
    for i in 0..MAX_DIGITS {
        let mut quot = 0;
        if num >= divisor {
            quot = num / divisor;
            num %= divisor;
        }
        tot |= quot;
        if tot != 0 || i == MAX_DIGITS - 1 {
            builder.push(b'0' + quot as u8); // quot is a single digit
            if (i % 3) == THOUSANDS_OFFSET && i < MAX_DIGITS - 1 {
                builder.extend_from_slice(separator);
            }
        }

        divisor /= 10;
    }
}

/// `FormatCommaNumber`.
pub(super) fn format_comma_number(builder: &mut Vec<u8>, number: i64) {
    let separator = separator(
        setting_text(&settings_game().locale.digit_group_separator),
        &header().digit_group_separator,
    );
    format_number(builder, number, separator);
}

/// `FormatNoCommaNumber`.
pub(super) fn format_no_comma_number(builder: &mut Vec<u8>, number: i64) {
    put!(builder, "{number}");
}

/// `FormatZerofillNumber`: `fmt`'s `{:0{}d}`, whose `fmt::format_error` for a negative width
/// nothing catches.
pub(super) fn format_zerofill_number(builder: &mut Vec<u8>, number: i64, count: i32) {
    let Ok(count) = usize::try_from(count) else {
        terminate("width/precision is out of range")
    };
    if number < 0 {
        builder.push(b'-');
    }
    let magnitude = number.unsigned_abs();
    let digits = magnitude.checked_ilog10().unwrap_or(0) as usize + 1 + usize::from(number < 0);
    // `{:0width$}` takes no width above 65535.
    builder.resize(builder.len() + count.saturating_sub(digits), b'0');
    put!(builder, "{magnitude}");
}

/// `FormatHexNumber`.
pub(super) fn format_hex_number(builder: &mut Vec<u8>, number: u64) {
    put!(builder, "0x{number:X}");
}

/// `{DECIMAL}`: `number` with its last `digits` digits behind the decimal separator.
pub(super) fn format_decimal(builder: &mut Vec<u8>, number: i64, digits: i32) {
    if digits == 0 {
        format_comma_number(builder, number);
        return;
    }

    let divisor = power_of_ten(digits).cast_signed();
    let fractional = number.wrapping_rem(divisor);
    format_comma_number(builder, number.wrapping_div(divisor));
    builder.extend_from_slice(get_decimal_separator());
    format_zerofill_number(builder, fractional, digits);
}

/// `FormatBytes`: format a given number as a number of bytes with the SI prefix.
pub(super) fn format_bytes(builder: &mut Vec<u8>, mut number: i64) {
    /*                               1   2^10  2^20  2^30  2^40  2^50  2^60 */
    const IEC_PREFIXES: [&str; 7] = ["", "Ki", "Mi", "Gi", "Ti", "Pi", "Ei"];

    native_assert!(number >= 0);

    let mut id = 1;
    while number >= 1024 * 1024 {
        number /= 1024;
        id += 1;
    }

    if number < 1024 {
        id = 0;
        put!(builder, "{number}");
    } else if number < 1024 * 10 {
        put!(builder, "{}", number / 1024);
        builder.extend_from_slice(get_decimal_separator());
        put!(builder, "{:02}", (number % 1024) * 100 / 1024);
    } else if number < 1024 * 100 {
        put!(builder, "{}", number / 1024);
        builder.extend_from_slice(get_decimal_separator());
        put!(builder, "{:01}", (number % 1024) * 10 / 1024);
    } else {
        native_assert!(number < 1024 * 1024);
        put!(builder, "{}", number / 1024);
    }

    native_assert!(id < IEC_PREFIXES.len());
    builder.extend_from_slice(NBSP);
    put!(builder, "{}B", IEC_PREFIXES[id]);
}

/// The parameter of `string + offset`.
fn string_parameter(string: StringID, offset: u8) -> StringParameterData<'static> {
    Integer(u64::from(string.base() + u32::from(offset)))
}

/// The parameter of a year.
fn year_parameter(ymd: YearMonthDay) -> StringParameterData<'static> {
    Integer(i64::from(ymd.year.base()).cast_unsigned())
}

/// `FormatYmdString`.
pub(super) fn format_ymd_string(builder: &mut Vec<u8>, date: CalendarDate, case_index: u32) {
    let ymd = convert_date_to_ymd(date);

    let tmp_params = [
        string_parameter(STR_DAY_NUMBER_1ST, ymd.day - 1),
        string_parameter(STR_MONTH_ABBREV_JAN, ymd.month),
        year_parameter(ymd),
    ];
    format_with(builder, STR_FORMAT_DATE_LONG, tmp_params, case_index);
}

/// `FormatMonthAndYear`.
pub(super) fn format_month_and_year(builder: &mut Vec<u8>, date: CalendarDate, case_index: u32) {
    let ymd = convert_date_to_ymd(date);

    let tmp_params = [
        string_parameter(STR_MONTH_JAN, ymd.month),
        year_parameter(ymd),
    ];
    format_with(builder, STR_FORMAT_DATE_SHORT, tmp_params, case_index);
}

/// `FormatTinyOrISODate`.
pub(super) fn format_tiny_or_iso_date(builder: &mut Vec<u8>, date: CalendarDate, str: StringID) {
    let ymd = convert_date_to_ymd(date);

    /* Day and month are zero-padded with ZEROFILL_NUM, hence the two 2s. */
    let tmp_params = [
        Integer(u64::from(ymd.day)),
        Integer(2),
        Integer(u64::from(ymd.month) + 1),
        Integer(2),
        year_parameter(ymd),
    ];
    format_with(builder, str, tmp_params, 0);
}

/// `FormatGenericCurrency`. `number` is a `Money`, whose arithmetic saturates.
pub(super) fn format_generic_currency(
    builder: &mut Vec<u8>,
    spec: CurrencySpecRef,
    mut number: i64,
    compact: bool,
) {
    /* We are going to make number absolute for printing, so
     * keep this piece of data as we need it later on */
    let negative = number < 0;

    number = number.saturating_mul(i64::from(spec.rate()));

    /* convert from negative */
    if number < 0 {
        put_utf8(builder, SCC_PUSH_COLOUR);
        put_utf8(builder, SCC_RED);
        builder.push(b'-');
        number = number.saturating_neg();
    }

    /* Add prefix part, following symbol_pos specification.
     * Here, it can can be either 0 (prefix) or 2 (both prefix and suffix).
     * The only remaining value is 1 (suffix), so everything that is not 1 */
    if spec.symbol_pos() != 1 {
        builder.extend_from_slice(text(spec.prefix()));
    }

    let mut number_str = STR_NULL;

    /* For huge numbers, compact the number. */
    if compact {
        /* Take care of the thousand rounding. Having 1 000 000 k
         * and 1 000 M is inconsistent, so always use 1 000 M. */
        if number >= 1_000_000_000_000_000 - 500_000_000 {
            number = number.saturating_add(500_000_000_000) / 1_000_000_000_000;
            number_str = STR_CURRENCY_SHORT_TERA;
        } else if number >= 1_000_000_000_000 - 500_000 {
            number = (number + 500_000_000) / 1_000_000_000;
            number_str = STR_CURRENCY_SHORT_GIGA;
        } else if number >= 1_000_000_000 - 500 {
            number = (number + 500_000) / 1_000_000;
            number_str = STR_CURRENCY_SHORT_MEGA;
        } else if number >= 1_000_000 {
            number = (number + 500) / 1_000;
            number_str = STR_CURRENCY_SHORT_KILO;
        }
    }

    let mut setting = setting_text(&settings_game().locale.digit_group_separator_currency);
    if setting.size == 0 {
        setting = get_currency().separator();
    }
    let separator = separator(setting, &header().digit_group_separator_currency);
    format_number(builder, number, separator);
    if number_str != STR_NULL {
        format_with(builder, number_str, [], 0);
    }

    /* Add suffix part, following symbol_pos specification.
     * Here, it can can be either 1 (suffix) or 2 (both prefix and suffix).
     * The only remaining value is 1 (prefix), so everything that is not 0 */
    if spec.symbol_pos() != 0 {
        builder.extend_from_slice(text(spec.suffix()));
    }

    if negative {
        put_utf8(builder, SCC_POP_COLOUR);
    }
}

/// The index of the first condition that holds, or the number of conditions.
fn first<const N: usize>(conditions: [bool; N]) -> u32 {
    conditions
        .iter()
        .take_while(|&&holds| !holds)
        .map(|_| 1)
        .sum()
}

/// `DeterminePluralForm`: determine the "plural" index given a plural form and a number.
/// `plural_form` is the plural form we want an index for.
pub(super) fn determine_plural_form(count: i64, plural_form: u32) -> u32 {
    /* The absolute value determines plurality */
    let n = count.unsigned_abs();
    // Ends in 1, but not in 11.
    let ends_in_1 = n % 10 == 1 && n % 100 != 11;
    // Does not end in 10 to 19.
    let no_teen = n % 100 < 10 || n % 100 >= 20;

    match plural_form {
        /* Two forms: singular used for one only.
         * Used in:
         *   Danish, Dutch, English, German, Norwegian, Swedish, Estonian, Finnish,
         *   Greek, Hebrew, Italian, Portuguese, Spanish, Esperanto */
        0 => first([n == 1]),

        /* Only one form.
         * Used in:
         *   Hungarian, Japanese, Turkish */
        1 => 0,

        /* Two forms: singular used for 0 and 1.
         * Used in:
         *   French, Brazilian Portuguese */
        2 => first([n <= 1]),

        /* Three forms: special cases for 0, and numbers ending in 1 except when ending in 11.
         * Note: Cases are out of order for hysterical reasons. '0' is last.
         * Used in:
         *   Latvian */
        3 => first([ends_in_1, n != 0]),

        /* Five forms: special cases for 1, 2, 3 to 6, and 7 to 10.
         * Used in:
         *   Gaelige (Irish) */
        4 => first([n == 1, n == 2, n < 7, n < 11]),

        /* Three forms: special cases for numbers ending in 1 except when ending in 11, and 2 to 9 except when ending in 12 to 19.
         * Used in:
         *   Lithuanian */
        5 => first([ends_in_1, n % 10 >= 2 && no_teen]),

        /* Three forms: special cases for numbers ending in 1 except when ending in 11, and 2 to 4 except when ending in 12 to 14.
         * Used in:
         *   Croatian, Russian, Ukrainian */
        6 => first([ends_in_1, (2..=4).contains(&(n % 10)) && no_teen]),

        /* Three forms: special cases for 1, and numbers ending in 2 to 4 except when ending in 12 to 14.
         * Used in:
         *   Polish */
        7 => first([n == 1, (2..=4).contains(&(n % 10)) && no_teen]),

        /* Four forms: special cases for numbers ending in 01, 02, and 03 to 04.
         * Used in:
         *   Slovenian */
        8 => first([n % 100 == 1, n % 100 == 2, n % 100 == 3 || n % 100 == 4]),

        /* Two forms: singular used for numbers ending in 1 except when ending in 11.
         * Used in:
         *   Icelandic */
        9 => first([ends_in_1]),

        /* Three forms: special cases for 1, and 2 to 4
         * Used in:
         *   Czech, Slovak */
        10 => first([n == 1, (2..=4).contains(&n)]),

        /* Two forms: cases for numbers ending with a consonant, and with a vowel.
         * Korean doesn't have the concept of plural, but depending on how a
         * number is pronounced it needs another version of a particle.
         * As such the plural system is misused to give this distinction.
         */
        11 => match n % 10 {
            0 // yeong
            | 1 // il
            | 3 // sam
            | 6 // yuk
            | 7 // chil
            | 8 // pal
            => 0,

            2 // i
            | 4 // sa
            | 5 // o
            | 9 // gu
            => 1,

            _ => not_reached(),
        },

        /* Four forms: special cases for 1, 0 and numbers ending in 02 to 10, and numbers ending in 11 to 19.
         * Used in:
         *  Maltese */
        12 => first([
            n == 1,
            n == 0 || (n % 100 > 1 && n % 100 < 11),
            n % 100 > 10 && n % 100 < 20,
        ]),

        /* Four forms: special cases for 1 and 11, 2 and 12, 3 .. 10 and 13 .. 19, other
         * Used in:
         *  Scottish Gaelic */
        13 => first([
            n == 1 || n == 11,
            n == 2 || n == 12,
            (n > 2 && n < 11) || (n > 12 && n < 20),
        ]),

        /* Three forms: special cases for 1, 0 and numbers ending in 01 to 19.
         * Used in:
         *   Romanian */
        14 => first([n == 1, n == 0 || (1..20).contains(&(n % 100))]),

        _ => not_reached(),
    }
}
