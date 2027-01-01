/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The `_exit` of the original that `migration.py coverage` builds. Its crash handler ends the
//! game with `_exit`, which skips the writing of gcov's counters, so a crash would look as if
//! nothing had run. The linker sends the game's calls here (`--wrap=_exit`). Compiled with
//! `rustc` alone.
#![no_std]

use core::ffi::c_int;

unsafe extern "C" {
    fn __gcov_dump();
    fn __real__exit(status: c_int) -> !;
}

/// Write the counters, then `_exit`.
#[unsafe(no_mangle)]
extern "C" fn __wrap__exit(status: c_int) -> ! {
    // SAFETY: Both take no pointer, and the game is linked with gcov's runtime.
    unsafe {
        __gcov_dump();
        __real__exit(status)
    }
}
