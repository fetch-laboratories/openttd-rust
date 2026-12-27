/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `fmt::localtime(time(nullptr))` and `fmt::gmtime(time(nullptr))`, for the dates of log lines
//! and file names. The C runtime converts, so that Rust and the C++ that remains read the time
//! zone from one source.

use std::ffi::c_int;
use std::time::{SystemTime, UNIX_EPOCH};

/// The fields of `struct tm` this module reads, in the layout both runtimes share, and room
/// for the members a runtime adds behind them.
#[repr(C)]
#[derive(Default)]
struct Tm {
    /// `tm_sec`.
    sec: c_int,
    /// `tm_min`.
    min: c_int,
    /// `tm_hour`.
    hour: c_int,
    /// `tm_mday`.
    mday: c_int,
    /// `tm_mon`, from zero.
    mon: c_int,
    /// `tm_year`, from 1900.
    year: c_int,
    /// `tm_wday`, `tm_yday` and `tm_isdst`.
    rest: [c_int; 3],
    /// `tm_gmtoff` and `tm_zone`.
    runtime: [usize; 2],
}

/// A date and time of day.
pub(crate) struct DateTime(Tm);

/// `time_t`, which has 32 bits on 32-bit Linux.
#[cfg(not(windows))]
type Time = libc::time_t;
/// `__time64_t`.
#[cfg(windows)]
type Time = i64;

/// `time(nullptr)`.
fn time() -> Time {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        Time::try_from(since.as_secs()).unwrap_or(Time::MAX)
    })
}

impl DateTime {
    /// The present: `fmt::localtime(time(nullptr))`.
    #[expect(unsafe_code, reason = "a C runtime call on two live variables")]
    pub(crate) fn local() -> Self {
        unsafe extern "C" {
            #[cfg(not(windows))]
            fn localtime_r(time: *const Time, result: *mut Tm) -> *mut Tm;
            #[cfg(windows)]
            fn _localtime64_s(result: *mut Tm, time: *const Time) -> c_int;
        }
        let time = time();
        let mut tm = Tm::default();
        // SAFETY: Both variables live for the call, and `Tm` is at least a `struct tm`.
        #[cfg(not(windows))]
        unsafe {
            localtime_r(&raw const time, &raw mut tm)
        };
        // SAFETY: As above.
        #[cfg(windows)]
        unsafe {
            _localtime64_s(&raw mut tm, &raw const time)
        };
        Self(tm)
    }

    /// The present in Coordinated Universal Time: `fmt::gmtime(time(nullptr))`.
    #[expect(unsafe_code, reason = "a C runtime call on two live variables")]
    pub(crate) fn utc() -> Self {
        unsafe extern "C" {
            #[cfg(not(windows))]
            fn gmtime_r(time: *const Time, result: *mut Tm) -> *mut Tm;
            #[cfg(windows)]
            fn _gmtime64_s(result: *mut Tm, time: *const Time) -> c_int;
        }
        let time = time();
        let mut tm = Tm::default();
        // SAFETY: As in `local`.
        #[cfg(not(windows))]
        unsafe {
            gmtime_r(&raw const time, &raw mut tm)
        };
        // SAFETY: As above.
        #[cfg(windows)]
        unsafe {
            _gmtime64_s(&raw mut tm, &raw const time)
        };
        Self(tm)
    }

    /// `{:%Y-%m-%d %H:%M:%S}`.
    pub(crate) fn date_and_time(&self) -> String {
        let tm = &self.0;
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            tm.year + 1900,
            tm.mon + 1,
            tm.mday,
            tm.hour,
            tm.min,
            tm.sec
        )
    }

    /// `{:%Y%m%d-%H%M}`.
    pub(crate) fn compact(&self) -> String {
        let tm = &self.0;
        format!(
            "{:04}{:02}{:02}-{:02}{:02}",
            tm.year + 1900,
            tm.mon + 1,
            tm.mday,
            tm.hour,
            tm.min
        )
    }
    /// `{:%Y%m%d%H%M%S}`.
    pub(crate) fn digits(&self) -> String {
        let tm = &self.0;
        format!(
            "{:04}{:02}{:02}{:02}{:02}{:02}",
            tm.year + 1900,
            tm.mon + 1,
            tm.mday,
            tm.hour,
            tm.min,
            tm.sec
        )
    }
}
