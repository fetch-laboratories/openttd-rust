/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared helpers from `string_func.h`, and the natural order and search of `string.cpp`.
//!
//! Contract: the comparisons run on the main thread or with the game-state mutex held, which
//! serialises them with a change of language.
use crate::byte_strings::{native_str_compare_ignore_case, native_str_contains_ignore_case};
use crate::control_codes::{SCC_CONTROL_END, SCC_CONTROL_START};
use crate::services::ByteSpan;
use crate::utf8;
pub use openttd_core::string_func::is_printable;
use openttd_core::string_type::{
    CHAR_TD_LRE, CHAR_TD_LRM, CHAR_TD_LRO, CHAR_TD_PDF, CHAR_TD_RLE, CHAR_TD_RLM, CHAR_TD_RLO,
};

/// `GetEnv`: the environment variable, and nothing when it is empty.
#[cfg(unix)]
pub(crate) fn get_env(variable: &str) -> Option<Vec<u8>> {
    let value = crate::stdio::fs2ottd(&std::env::var_os(variable)?);
    (!value.is_empty()).then_some(value)
}

/// `GetEnv`: the environment variable, and nothing when it is empty. Its bytes are those of the C
/// library, in the code page of the system, as the original takes them.
#[cfg(windows)]
#[expect(unsafe_code, reason = "reads a string of the C library")]
pub(crate) fn get_env(variable: &str) -> Option<Vec<u8>> {
    unsafe extern "C" {
        /// `getenv` of the C library that the game links.
        fn getenv(variable: *const std::ffi::c_char) -> *const std::ffi::c_char;
    }
    let variable = std::ffi::CString::new(variable).expect("a name without a NUL");
    // SAFETY: The name ends in a NUL. The result is null or a string, which lasts until something
    // changes the environment, as nothing in the game does.
    let value = unsafe {
        let value = getenv(variable.as_ptr());
        if value.is_null() {
            return None;
        }
        std::ffi::CStr::from_ptr(value)
    };
    (!value.is_empty()).then(|| value.to_bytes().to_vec())
}

/// `IsValidChar`: only allow certain keys. You can define the filter to be used. This makes
/// sure no invalid keys can get into an editbox, like BELL.
#[must_use]
pub fn is_valid_char(key: u32, afilter: crate::string_type::CharSetFilter) -> bool {
    use crate::string_type::CharSetFilter;
    match afilter {
        CharSetFilter::CS_ALPHANUMERAL => is_printable(key),
        CharSetFilter::CS_NUMERAL => (u32::from(b'0')..=u32::from(b'9')).contains(&key),
        CharSetFilter::CS_NUMERAL_SPACE => {
            (u32::from(b'0')..=u32::from(b'9')).contains(&key) || key == u32::from(b' ')
        }
        CharSetFilter::CS_NUMERAL_SIGNED => {
            (u32::from(b'0')..=u32::from(b'9')).contains(&key) || key == u32::from(b'-')
        }
        CharSetFilter::CS_ALPHA => {
            is_printable(key) && !(u32::from(b'0')..=u32::from(b'9')).contains(&key)
        }
        CharSetFilter::CS_HEXADECIMAL => {
            (u32::from(b'0')..=u32::from(b'9')).contains(&key)
                || (u32::from(b'a')..=u32::from(b'f')).contains(&key)
                || (u32::from(b'A')..=u32::from(b'F')).contains(&key)
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// `Utf16IsLeadSurrogate`: is the given character a lead surrogate code point?
#[cfg(any(feature = "icu-i18n", all(not(openttd_dedicated), any(windows, test))))]
pub(crate) const fn utf16_is_lead_surrogate(c: u32) -> bool {
    c >= 0xD800 && c <= 0xDBFF
}

/// `Utf16IsTrailSurrogate`: is the given character a trail surrogate code point?
#[cfg(all(not(openttd_dedicated), any(windows, test)))]
pub(crate) const fn utf16_is_trail_surrogate(c: u32) -> bool {
    c >= 0xDC00 && c <= 0xDFFF
}

/// `Utf16DecodeSurrogate`: convert a UTF-16 surrogate pair to the corresponding Unicode character.
#[cfg(any(feature = "icu-i18n", all(not(openttd_dedicated), any(windows, test))))]
pub(crate) const fn utf16_decode_surrogate(lead: u32, trail: u32) -> u32 {
    0x10000_u32.wrapping_add(((lead.wrapping_sub(0xD800)) << 10) | trail.wrapping_sub(0xDC00))
}

/// `IsTextDirectionChar`: is the given character a text direction character, i.e. is it used to
/// influence the text direction?
pub(crate) const fn is_text_direction_char(c: u32) -> bool {
    matches!(
        c,
        CHAR_TD_LRM
            | CHAR_TD_RLM
            | CHAR_TD_LRE
            | CHAR_TD_RLE
            | CHAR_TD_LRO
            | CHAR_TD_RLO
            | CHAR_TD_PDF
    )
}

/// `IsWhitespace`: check whether UNICODE character is whitespace or not, i.e. whether this is a
/// potential line-break character.
/// See <http://www.fileformat.info/info/unicode/category/Zs/list.htm>.
#[must_use]
pub const fn is_whitespace(c: u32) -> bool {
    c == 0x0020 /* SPACE */ || c == 0x3000 /* IDEOGRAPHIC SPACE */
}

/// `Utf8View::iterator::operator*`: the character at `position`, or `?` for a malformed one.
pub(crate) fn char_at(str: &[u8], position: usize) -> u32 {
    let decoded = utf8::decode(&str[position..]);
    if decoded.length > 0 {
        decoded.codepoint
    } else {
        u32::from(b'?')
    }
}

/// `Utf8View`: the byte offset and the character of each step through `str`.
pub(crate) fn utf8_view(str: &[u8]) -> impl Iterator<Item = (usize, u32)> {
    let step = |position| (position < str.len()).then_some(position);
    std::iter::successors(step(0), move |&position| step(utf8::next(str, position)))
        .map(|position| (position, char_at(str, position)))
}

/// `Utf8StringLength`: the length of a UTF-8 encoded string in characters, and thus not the number
/// of bytes that the encoded string contains.
pub(crate) fn utf8_string_length(str: &[u8]) -> usize {
    utf8_view(str).count()
}

/// `IsGarbageCharacter`: test if a unicode character is considered garbage to be skipped.
fn is_garbage_character(c: u32) -> bool {
    if (u32::from(b'0')..=u32::from(b'9')).contains(&c) {
        return false;
    }
    if (u32::from(b'A')..=u32::from(b'Z')).contains(&c) {
        return false;
    }
    if (u32::from(b'a')..=u32::from(b'z')).contains(&c) {
        return false;
    }
    if (SCC_CONTROL_START..=SCC_CONTROL_END).contains(&c) {
        return true;
    }
    if (0xC0..=0x0010_FFFF).contains(&c) {
        return false;
    }

    true
}

/// `SkipGarbage`: skip some of the 'garbage' in the string that we don't want to use to sort on.
/// This way the alphabetical sorting will work better as we would be actually using those
/// characters instead of some other characters such as spaces and tildes at the begin of the name.
fn skip_garbage(str: &[u8]) -> &[u8] {
    let start = utf8_view(str).find(|&(_, c)| !is_garbage_character(c));
    &str[start.map_or(str.len(), |(position, _)| position)..]
}

/// `StrNaturalCompare`: compares two strings using case insensitive natural sort.
///
/// `ignore_garbage_at_front` skips punctuation characters in the front. Returns less than zero
/// if `s1 < s2`, zero if `s1 == s2`, greater than zero if `s1 > s2`.
#[must_use]
pub fn str_natural_compare(mut s1: &[u8], mut s2: &[u8], ignore_garbage_at_front: bool) -> i32 {
    if ignore_garbage_at_front {
        s1 = skip_garbage(s1);
        s2 = skip_garbage(s2);
    }

    #[cfg(feature = "icu-i18n")]
    if let Some(result) = crate::icu::string_compare(s1, s2) {
        return result;
    }

    #[cfg(windows)]
    {
        let res = crate::win32::ottd_string_compare(s1, s2);
        if res != 0 {
            return res - 2; // Convert to normal C return values.
        }
    }

    /* Do a normal comparison if ICU is missing or if we cannot create a collator. */
    native_str_compare_ignore_case(s1, s2)
}

/// The locale-aware search of ICU, then of the operating system; `None` when neither is
/// supported.
fn locale_contains(str: &[u8], value: &[u8], case_insensitive: bool) -> Option<bool> {
    #[cfg(feature = "icu-i18n")]
    if let Some(found) = crate::icu::string_contains(str, value, case_insensitive) {
        return Some(found);
    }

    #[cfg(windows)]
    if let Some(found) = crate::win32::win32_string_contains(str, value, case_insensitive) {
        return Some(found);
    }

    #[cfg(not(any(windows, feature = "icu-i18n")))]
    let _ = (str, value, case_insensitive);
    None
}

/// `str.find(value) != str.npos`.
pub(crate) fn contains(str: &[u8], value: &[u8]) -> bool {
    value.is_empty() || str.windows(value.len()).any(|window| window == value)
}

/// `StrNaturalContains`: checks if a string is contained in another string with a locale-aware
/// comparison that is case sensitive.
pub(crate) fn str_natural_contains(str: &[u8], value: &[u8]) -> bool {
    locale_contains(str, value, false).unwrap_or_else(|| contains(str, value))
}

/// `StrNaturalContainsIgnoreCase`: checks if a string is contained in another string with a
/// locale-aware comparison that is case insensitive.
pub(crate) fn str_natural_contains_ignore_case(str: &[u8], value: &[u8]) -> bool {
    locale_contains(str, value, true).unwrap_or_else(|| native_str_contains_ignore_case(str, value))
}

/* Exports for the C++ facades of string_func.h. */

/// `StrNaturalCompare`.
///
/// # Safety
/// `s1` and `s2` view live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_str_natural_compare(
    s1: ByteSpan,
    s2: ByteSpan,
    ignore_garbage_at_front: bool,
) -> i32 {
    // SAFETY: This function's contract.
    let (s1, s2) = unsafe { (s1.bytes(), s2.bytes()) };
    str_natural_compare(s1, s2, ignore_garbage_at_front)
}

/// `StrNaturalContains`.
///
/// # Safety
/// `str` and `value` view live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_str_natural_contains(str: ByteSpan, value: ByteSpan) -> u8 {
    // SAFETY: This function's contract.
    let (str, value) = unsafe { (str.bytes(), value.bytes()) };
    u8::from(str_natural_contains(str, value))
}

/// `StrNaturalContainsIgnoreCase`.
///
/// # Safety
/// `str` and `value` view live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_str_natural_contains_ignore_case(
    str: ByteSpan,
    value: ByteSpan,
) -> u8 {
    // SAFETY: This function's contract.
    let (str, value) = unsafe { (str.bytes(), value.bytes()) };
    u8::from(str_natural_contains_ignore_case(str, value))
}

/// `IsValidChar`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_is_valid_char(
    key: u32,
    afilter: crate::string_type::CharSetFilter,
) -> u8 {
    u8::from(is_valid_char(key, afilter))
}

#[cfg(test)]
mod tests {
    use super::{char_at, utf8_string_length, utf8_view};

    #[test]
    fn utf8_view_empty() {
        let actual: Vec<(usize, u32)> = utf8_view(b"").collect();
        assert!(actual.is_empty());
        assert_eq!(utf8_string_length(b""), 0);
    }

    #[test]
    fn utf8_view_invalid() {
        /* "\u1234\x80\x80" "a\xFF\x80\x80\x80\x80\x80" "b\xF0" */
        let bytes = b"\xE1\x88\xB4\x80\x80a\xFF\x80\x80\x80\x80\x80b\xF0";
        let expected: [(usize, u32); 5] = [
            (0, 0x1234),
            (5, u32::from(b'a')),
            (6, u32::from(b'?')),
            (12, u32::from(b'b')),
            (13, u32::from(b'?')),
        ];
        let actual: Vec<(usize, u32)> = utf8_view(bytes).collect();
        assert_eq!(actual, expected);
        assert_eq!(utf8_string_length(bytes), 5);
        for (offset, codepoint) in expected {
            assert_eq!(char_at(bytes, offset), codepoint);
        }
    }

    #[test]
    fn utf8_view_iterate() {
        /* "\u1234a\0b\U00012345" */
        let bytes = b"\xE1\x88\xB4a\0b\xF0\x92\x8D\x85";
        let expected: [(usize, u32); 5] = [
            (0, 0x1234),
            (3, u32::from(b'a')),
            (4, 0),
            (5, u32::from(b'b')),
            (6, 0x0001_2345),
        ];
        let actual: Vec<(usize, u32)> = utf8_view(bytes).collect();
        assert_eq!(actual, expected);
        assert_eq!(utf8_string_length(bytes), 5);
        for (offset, codepoint) in expected {
            assert_eq!(char_at(bytes, offset), codepoint);
        }
    }
}
