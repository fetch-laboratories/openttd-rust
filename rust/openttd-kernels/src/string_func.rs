/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared helpers from `string_func.h`, and the natural order and search of `string.cpp`.
//!
//! Contract: the comparisons run on the main thread or with the game-state mutex held, which
//! serialises them with a change of language. The native table is bound once, before `main`.
use crate::byte_strings::{native_str_compare_ignore_case, native_str_contains_ignore_case};
use crate::control_codes::{SCC_CONTROL_END, SCC_CONTROL_START};
use crate::game_state::ServiceSlot;
use crate::services::ByteSpan;
use crate::utf8;
pub use openttd_core::string_func::is_printable;
use openttd_core::string_type::{
    CHAR_TD_LRE, CHAR_TD_LRM, CHAR_TD_LRO, CHAR_TD_PDF, CHAR_TD_RLE, CHAR_TD_RLM, CHAR_TD_RLO,
};

crate::abi::service_table! {
    fn abi_service_table;
    /// The operating system's comparison and search of text in the current locale, which stay
    /// native with the platform layer.
    "OpenTTDStringServices" ["string"] => pub struct Services {
        /// `OTTDStringCompare` of Windows: 1, 2 or 3 for less, equal or greater, or
        /// 0 when it is not supported.
        pub os_string_compare: extern "C" fn(ByteSpan, ByteSpan) -> i32,
        /// `Win32StringContains`: 1 if the value was found, 0 if it was
        /// not found, or -1 when it is not supported.
        pub os_string_contains: extern "C" fn(ByteSpan, ByteSpan, bool) -> i32,
    }
}

/// The bound table; the native table binds before `main`.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_string_bind(services: *const Services) {
    // The caller's contract: the table lives for the process.
    SERVICES.exchange(services);
}

/// The bound table; a call before the native table binds aborts.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
fn services() -> &'static Services {
    // SAFETY: The slot holds null or a table that lives for the process, bound before `main`.
    let table = unsafe { *SERVICES.get() };
    if table.is_null() {
        std::process::abort();
    }
    // SAFETY: As above.
    unsafe { &*table }
}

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
pub(crate) const fn is_whitespace(c: u32) -> bool {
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
/// `ignore_garbage_at_front` skips punctuation characters in the front. Returns less than zero
/// if `s1 < s2`, zero if `s1 == s2`, greater than zero if `s1 > s2`.
pub(crate) fn str_natural_compare(
    mut s1: &[u8],
    mut s2: &[u8],
    ignore_garbage_at_front: bool,
) -> i32 {
    if ignore_garbage_at_front {
        s1 = skip_garbage(s1);
        s2 = skip_garbage(s2);
    }

    #[cfg(feature = "icu-i18n")]
    if let Some(result) = crate::icu::string_compare(s1, s2) {
        return result;
    }

    let res = (services().os_string_compare)(ByteSpan::of(s1), ByteSpan::of(s2));
    if res != 0 {
        return res - 2; // Convert to normal C return values.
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

    let res =
        (services().os_string_contains)(ByteSpan::of(str), ByteSpan::of(value), case_insensitive);
    (res >= 0).then_some(res > 0)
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
/// Test-only: the operating system's functions, which answer as Linux does.
#[cfg(test)]
pub(crate) mod testing {
    use super::{ByteSpan, SERVICES, Services};

    extern "C" fn not_supported(_: ByteSpan, _: ByteSpan) -> i32 {
        0
    }

    /// Bind a table without a comparison or a search of the operating system's.
    pub(crate) fn bind() {
        static TABLE: Services = Services {
            os_string_compare: not_supported,
            ..Services::TEST_TABLE
        };
        SERVICES.exchange(&raw const TABLE);
    }
}
