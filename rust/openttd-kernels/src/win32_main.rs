/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/windows/win32_main.cpp`: implementation main for Windows.

use openttd_core::byte_strings::WHITESPACE_NO_NEWLINE;
use openttd_core::string_consumer::{SeparatorUsage, StringConsumer};

/// `ParseCommandLine`: the arguments of a command line. A quote only counts at the start of an
/// argument, and ends one without a blank behind it.
fn parse_command_line(line: &[u8]) -> Vec<&[u8]> {
    let mut arguments = Vec::new();

    let mut consumer = StringConsumer::new(line);
    while consumer.any_bytes_left() {
        consumer.skip_until_char_not_in(WHITESPACE_NO_NEWLINE);
        if !consumer.any_bytes_left() {
            break;
        }

        arguments.push(if consumer.read_if(b"\"") {
            /* special handling when quoted */
            consumer.read_until_char(b'"', SeparatorUsage::SKIP_ONE_SEPARATOR)
        } else {
            consumer.read_until_char_in(WHITESPACE_NO_NEWLINE)
        });
    }

    arguments
}

/// `WinMain`, but for what stays in C++: the frame, which holds an exception that a script raises,
/// what follows from it, and the end of the timer's resolution behind both. Returns the exit
/// status.
///
/// # Safety
/// `frame` is the caller's live one.
#[cfg(windows)]
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export that calls the system")]
unsafe extern "C" fn openttd_rust_win32_main(
    services: &'static crate::session::Services,
    frame: *mut crate::session::Frame,
) -> i32 {
    use windows_sys::Win32::Globalization::CP_UTF8;
    use windows_sys::Win32::Media::timeBeginPeriod;
    use windows_sys::Win32::System::Console::SetConsoleOutputCP;
    use windows_sys::Win32::System::Environment::GetCommandLineW;
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    /// `_OUT_TO_MSGBOX`.
    const OUT_TO_MSGBOX: std::ffi::c_int = 2;
    unsafe extern "C" {
        fn _set_error_mode(mode: std::ffi::c_int) -> std::ffi::c_int;
    }

    /* Set system timer resolution to 1ms. */
    // SAFETY: The call takes a number.
    unsafe { timeBeginPeriod(1) };

    crate::crashlog::initialise_crash_log();

    /* Convert the command line to valid UTF-8. */
    // SAFETY: The system's string ends in a NUL and lives for the process.
    let cmdline = crate::win32::from_wide(unsafe {
        let line = GetCommandLineW();
        std::slice::from_raw_parts(line, libc::wcslen(line))
    });
    let cmdline = crate::string_validation::str_make_valid(&cmdline);

    /* Set the console codepage to UTF-8. */
    // SAFETY: The call takes a number.
    unsafe { SetConsoleOutputCP(CP_UTF8) };

    if cfg!(feature = "native-debug") {
        crate::os::create_console();
    }

    // SAFETY: Both calls take a number at most.
    unsafe {
        _set_error_mode(OUT_TO_MSGBOX); // force assertion output to messagebox

        /* setup random seed to something quite random */
        crate::random_func::set_random_seed(GetTickCount());
    }

    let arguments = parse_command_line(&cmdline);
    crate::openttd::startup::openttd_main(services, frame, &arguments)
}

#[cfg(test)]
mod tests {
    use super::parse_command_line;

    /// By the statements of the original, whose own function no test of it can call.
    #[test]
    fn a_command_line_splits_at_blanks_and_quotes() {
        for (line, expected) in [
            ("openttd.exe -g a.sav", &["openttd.exe", "-g", "a.sav"][..]),
            (
                "\"C:\\Open TTD\\openttd.exe\" -D",
                &["C:\\Open TTD\\openttd.exe", "-D"],
            ),
            ("  a \t b  ", &["a", "b"]),
            ("", &[]),
            (" \t", &[]),
            // An empty argument, and one that no quote ends.
            ("a \"\" b", &["a", "", "b"]),
            ("a \"b c", &["a", "b c"]),
            ("a \"", &["a", ""]),
            // A quote ends an argument without a blank, and is plain text inside one.
            ("\"a\"b", &["a", "b"]),
            ("a\"b c\"", &["a\"b", "c\""]),
            // A line feed separates nothing.
            ("a\nb c", &["a\nb", "c"]),
        ] {
            let expected: Vec<_> = expected.iter().map(|text| text.as_bytes()).collect();
            assert_eq!(parse_command_line(line.as_bytes()), expected, "{line:?}");
        }
    }
}
