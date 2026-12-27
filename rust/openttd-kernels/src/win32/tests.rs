/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The system calls whose results a program sees. The expected orders and matches are those of the
//! C++ bodies on Windows Server 2022 and 2025.

use super::*;
use crate::test_kit::TestDir;
use windows_sys::Win32::Foundation::EXCEPTION_ACCESS_VIOLATION;
use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;

/// `RaiseException(code, 0, 0, nullptr)`.
#[expect(unsafe_code, reason = "a system call without a precondition")]
fn raise(code: u32) {
    // SAFETY: It has no arguments.
    unsafe { RaiseException(code, 0, 0, null()) };
}

#[test]
fn a_guard_returns_from_every_exception_and_works_again() {
    const CPP_EXCEPTION: u32 = 0xE06D_7363;
    let mut calls = 0;
    assert_eq!(guard(|| calls += 1), Ok(()));
    // A code of 0 differs from a normal end too.
    for code in [EXCEPTION_ACCESS_VIOLATION.cast_unsigned(), CPP_EXCEPTION, 0] {
        let mut returned = false;
        let guarded = guard(|| {
            raise(code);
            returned = true;
        });
        assert_eq!(guarded, Err(code));
        assert!(!returned);
        // An inner guard takes the exception, and the outer one sees a normal end.
        let inner = guard(|| assert_eq!(guard(|| raise(code)), Err(code)));
        assert_eq!(inner, Ok(()));
    }
    assert_eq!(guard(|| calls += 1), Ok(()));
    assert_eq!(calls, 2);
}

#[test]
fn a_text_is_converted_where_it_fits() {
    let mut buffer = [7_u16; 4];
    convert_to_fs("a\u{e4}".as_bytes(), &mut buffer);
    assert_eq!(buffer, [0x61, 0xE4, 0, 7]);
    convert_to_fs(b"abcd", &mut buffer);
    assert_eq!(buffer[0], 0);
}

/// The order of two texts, both ways round.
fn order(a: &str, b: &str) -> i32 {
    let result = ottd_string_compare(a.as_bytes(), b.as_bytes()) - 2;
    assert_eq!(ottd_string_compare(b.as_bytes(), a.as_bytes()) - 2, -result);
    result
}

fn assert_orders() {
    for (a, b, expected) in [
        ("save 2", "save 10", -1),
        ("007", "7", -1),
        ("1.10", "1.9", 1),
        ("a", "B", -1),
        ("A", "a", 0),
        ("e", "\u{e9}", -1),
        ("\u{e9}", "f", -1),
        ("", "a", -1),
        ("", "", 0),
        ("co-op", "coop", 1),
        // The comparison goes on behind a NUL.
        ("a\0b", "a\0c", -1),
    ] {
        assert_eq!(order(a, b), expected, "{a:?} {b:?}");
    }
}

#[test]
fn texts_sort_and_match_as_the_system_says() {
    // Before a language names its locale, and in one.
    assert_orders();
    win32_set_current_locale_name(b"en_GB");
    assert_orders();

    let contains = |str: &str, value: &str, case_insensitive| {
        win32_string_contains(str.as_bytes(), value.as_bytes(), case_insensitive)
    };
    for (str, value, exact, ignoring_case) in [
        ("Hello", "ell", true, true),
        ("Hello", "ELL", false, true),
        ("Stra\u{df}e", "ss", true, true),
        ("caf\u{e9}", "cafe\u{301}", true, true),
        ("caf\u{e9}", "e", false, false),
        ("co-op", "coop", false, false),
    ] {
        assert_eq!(contains(str, value, false), Some(exact), "{str} {value}");
        assert_eq!(
            contains(str, value, true),
            Some(ignoring_case),
            "{str} {value}"
        );
    }
    // An empty text is not supported, and the caller searches itself.
    assert_eq!(contains("Hello", "", false), None);
    assert_eq!(contains("", "a", true), None);
}

/// A shorter name keeps the end of the longer one before it, and the texts still sort.
#[test]
#[expect(unsafe_code, reason = "a load of the static of the test's own process")]
fn a_shorter_locale_keeps_the_end_of_the_longer_one() {
    // SAFETY: Each test has its own process.
    let name = || String::from_utf16_lossy(until_nul(unsafe { &*CUR_ISO_LOCALE.get() }));
    win32_set_current_locale_name(b"zh_TW");
    assert_eq!(name(), "zh-Hant");
    win32_set_current_locale_name(b"de_DE");
    assert_eq!(name(), "de-DEnt");
    crate::language::testing::install_winlangid(0x0407);
    assert_orders();
}

#[test]
fn the_locale_names_a_language_and_a_country() {
    let locale = get_current_locale(None).expect("the system knows its locale");
    let is_upper = [false, false, false, true, true];
    assert!(
        locale.len() == 5
            && locale[2] == b'_'
            && (locale.iter().zip(is_upper))
                .enumerate()
                .all(|(i, (c, upper))| i == 2 || c.is_ascii_uppercase() == upper)
    );
}

#[test]
fn a_linefeed_becomes_a_carriage_return_and_a_linefeed() {
    for (text, expected) in [
        ("", ""),
        ("a", "a"),
        ("\na\n\nb\n", "\r\na\r\n\r\nb\r\n"),
        ("a\r\n", "a\r\r\n"),
    ] {
        assert_eq!(convert_lf_to_cr_lf(text.as_bytes()), expected.as_bytes());
    }
}

/// With a console the information goes to the stream of the C runtime, wherever that writes.
#[test]
#[expect(unsafe_code, reason = "reopens the C runtime's stream")]
fn information_goes_to_the_console_stream() {
    unsafe extern "C" {
        fn _wfreopen(name: *const u16, mode: *const u16, file: *mut c_void) -> *mut c_void;
    }
    let dir = TestDir::new();
    let name = ottd2fs_terminated(&dir.name("log"));
    // SAFETY: The strings are terminated, and the stream is the runtime's own.
    let file = unsafe { _wfreopen(name.as_ptr(), w!("w"), stderr()) };
    assert!(!file.is_null());
    HAS_CONSOLE.store(true, Ordering::Relaxed);
    show_info("h\u{e9}llo".as_bytes());
    crate::stdio::flush_file(stderr());
    let text = std::fs::read(dir.path().join("log")).expect("the stream's file");
    assert_eq!(text, "h\u{e9}llo\r\n".as_bytes());
}
