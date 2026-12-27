/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `fmt::localtime(time(nullptr))` and `fmt::gmtime(time(nullptr))`, for the dates of log lines
//! and file names. The C runtime converts, so that Rust and the C++ that remains read the time
//! zone from one source.

use libc::tm as Tm;
use std::mem::MaybeUninit;

/// A date and time of day.
pub(crate) struct DateTime(Tm);

/// `time(nullptr)`.
#[expect(unsafe_code, reason = "a C runtime call without arguments")]
fn time() -> libc::time_t {
    // SAFETY: A null pointer asks for the returned value alone.
    unsafe { libc::time(std::ptr::null_mut()) }
}

impl DateTime {
    /// The present: `fmt::localtime(time(nullptr))`.
    #[expect(unsafe_code, reason = "a C runtime call on two live variables")]
    pub(crate) fn local() -> Self {
        let time = time();
        let mut tm = MaybeUninit::<Tm>::zeroed();
        // SAFETY: Both variables live for the call, and a zeroed `struct tm` is a valid one.
        unsafe {
            #[cfg(unix)]
            libc::localtime_r(&raw const time, tm.as_mut_ptr());
            #[cfg(windows)]
            libc::localtime_s(tm.as_mut_ptr(), &raw const time);
            Self(tm.assume_init())
        }
    }

    /// The present in Coordinated Universal Time: `fmt::gmtime(time(nullptr))`.
    #[expect(unsafe_code, reason = "a C runtime call on two live variables")]
    pub(crate) fn utc() -> Self {
        let time = time();
        let mut tm = MaybeUninit::<Tm>::zeroed();
        // SAFETY: Both variables live for the call, and a zeroed `struct tm` is a valid one.
        unsafe {
            #[cfg(unix)]
            libc::gmtime_r(&raw const time, tm.as_mut_ptr());
            #[cfg(windows)]
            libc::gmtime_s(tm.as_mut_ptr(), &raw const time);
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
