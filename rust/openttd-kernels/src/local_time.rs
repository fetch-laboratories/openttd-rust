/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `fmt::localtime(time(nullptr))` and `fmt::gmtime(time(nullptr))`, for the dates of log lines
//! and file names. The C runtime converts, so that Rust and the C++ that remains read the time
//! zone from one source.

#[cfg(unix)]
use libc::{gmtime_r, localtime_r, tm as Tm};
#[cfg(windows)]
use std::ffi::c_int;
use std::mem::MaybeUninit;

#[cfg(windows)]
use CrtTime as Tm;

/// `struct tm` of the Windows runtime, for which `windows-sys` has no binding.
#[cfg(windows)]
#[repr(C)]
struct CrtTime {
    tm_sec: c_int,
    tm_min: c_int,
    tm_hour: c_int,
    tm_mday: c_int,
    /// From zero.
    tm_mon: c_int,
    /// From 1900.
    tm_year: c_int,
    /// `tm_wday`, `tm_yday` and `tm_isdst`.
    rest: [c_int; 3],
}

/// A date and time of day.
pub(crate) struct DateTime(Tm);

/// `time(nullptr)`.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a C runtime call without arguments")]
fn time() -> libc::time_t {
    // SAFETY: A null pointer asks for the returned value alone.
    unsafe { libc::time(std::ptr::null_mut()) }
}

/// `time(nullptr)`.
#[cfg(windows)]
fn time() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
    })
}

impl DateTime {
    /// The present: `fmt::localtime(time(nullptr))`.
    #[expect(unsafe_code, reason = "a C runtime call on two live variables")]
    pub(crate) fn local() -> Self {
        #[cfg(windows)]
        unsafe extern "C" {
            fn _localtime64_s(result: *mut Tm, time: *const i64) -> c_int;
        }
        let time = time();
        let mut tm = MaybeUninit::<Tm>::zeroed();
        // SAFETY: Both variables live for the call, and a zeroed `struct tm` is a valid one.
        unsafe {
            #[cfg(unix)]
            localtime_r(&raw const time, tm.as_mut_ptr());
            #[cfg(windows)]
            _localtime64_s(tm.as_mut_ptr(), &raw const time);
            Self(tm.assume_init())
        }
    }

    /// The present in Coordinated Universal Time: `fmt::gmtime(time(nullptr))`.
    #[expect(unsafe_code, reason = "a C runtime call on two live variables")]
    pub(crate) fn utc() -> Self {
        #[cfg(windows)]
        unsafe extern "C" {
            fn _gmtime64_s(result: *mut Tm, time: *const i64) -> c_int;
        }
        let time = time();
        let mut tm = MaybeUninit::<Tm>::zeroed();
        // SAFETY: Both variables live for the call, and a zeroed `struct tm` is a valid one.
        unsafe {
            #[cfg(unix)]
            gmtime_r(&raw const time, tm.as_mut_ptr());
            #[cfg(windows)]
            _gmtime64_s(tm.as_mut_ptr(), &raw const time);
            Self(tm.assume_init())
        }
    }

    /// `{:%Y-%m-%d %H:%M:%S}`.
    pub(crate) fn date_and_time(&self) -> String {
        let tm = &self.0;
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }

    /// `{:%Y%m%d-%H%M}`.
    pub(crate) fn compact(&self) -> String {
        let tm = &self.0;
        format!(
            "{:04}{:02}{:02}-{:02}{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min
        )
    }
    /// `{:%Y%m%d%H%M%S}`.
    pub(crate) fn digits(&self) -> String {
        let tm = &self.0;
        format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}
