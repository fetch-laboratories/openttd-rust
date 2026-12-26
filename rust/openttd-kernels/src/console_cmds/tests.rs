/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tests of what no scenario shows: a command that throws.

use super::{game, scripts};
use crate::console::{IConsoleCmdProc, Services, Threw, bind, cmd_register};
use crate::console_func::iconsole_cmd_exec;
use crate::fileio_func::fixture::TestSearchPaths;
use crate::news_func::testing::take;
use crate::services::ByteSpan;
use crate::test_kit::{TestDir, leak};
use crate::timer_game_calendar::{CalendarYear, convert_ymd_to_date};
use crate::timer_game_common::{self as clock, ConsoleException};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static MARKS: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
}

/// Record the argument.
fn mark(argv: &[&[u8]]) -> bool {
    MARKS.with(|marks| marks.borrow_mut().push(argv[1].to_vec()));
    true
}

fn throw(_: &[&[u8]], _: *mut ConsoleException) -> Result<bool, Threw> {
    Err(Threw)
}

/// Scripts that nest, the inner one of which throws, and the commands they use.
fn scripts() -> (TestDir, TestSearchPaths) {
    take();
    cmd_register(
        b"exec",
        IConsoleCmdProc::RustCaller(scripts::con_exec),
        None,
    );
    cmd_register(
        b"schedule",
        IConsoleCmdProc::Rust(scripts::con_schedule),
        None,
    );
    cmd_register(b"mark", IConsoleCmdProc::Rust(mark), None);
    cmd_register(b"throw", IConsoleCmdProc::RustCaller(throw), None);
    let dir = TestDir::new();
    dir.write("outer.scr", b"mark outer\nexec inner.scr\nmark never\n");
    dir.write("inner.scr", b"mark inner\nthrow\nmark never\n");
    let paths = TestSearchPaths::new(&[&dir]);
    (dir, paths)
}

fn marks() -> Vec<Vec<u8>> {
    MARKS.with(RefCell::take)
}

/// A command that throws ends the script it is in and the one around it, and leaves the depth:
/// `ConExec` has no guard, so unwinding skips the decrement.
#[test]
fn a_throw_ends_both_scripts_and_keeps_the_depth() {
    let _files = scripts();
    let exec = |command: &[u8]| iconsole_cmd_exec(command, 0, std::ptr::null_mut());
    assert_eq!(exec(b"exec outer.scr"), Err(Threw));
    assert_eq!(marks(), [&b"outer"[..], b"inner"]);
    assert_eq!(scripts::script_current_depth(), 2);
    assert_eq!(take(), []);
}

/// A throw in the scheduled script comes back through the calendar's `Elapsed`, and the schedule
/// was emptied before the script ran.
#[test]
fn a_throw_in_the_scheduled_script_reaches_the_calendar() {
    let _files = scripts();
    scripts::SCHEDULED_MONTHLY_TIMER.register_calendar();
    crate::session::set_game_mode(crate::openttd::GameMode::GM_NORMAL);
    // `CalendarTime::DEF_MINUTES_PER_YEAR`: a day has 74 ticks.
    let economy = &crate::settings_type::settings_game().economy;
    economy.minutes_per_calendar_year.set(12);
    // The last tick of a month's last day.
    let last_day = |month, day| {
        let year = CalendarYear::from_base(1950);
        clock::set_calendar_year(year);
        clock::set_calendar_month(month);
        clock::set_calendar_date(convert_ymd_to_date(year, month, day));
        clock::set_calendar_date_fract(73);
    };
    let elapse = || crate::timer_game_calendar::elapsed(1, std::ptr::null_mut());

    let scheduled = iconsole_cmd_exec(
        b"schedule on-next-calendar-month outer.scr",
        0,
        std::ptr::null_mut(),
    );
    assert_eq!(scheduled, Ok(()));
    last_day(0, 30);
    assert!(elapse(), "a new day is no new month");
    assert_eq!(marks(), [] as [&[u8]; 0]);
    last_day(0, 31);
    assert!(!elapse(), "the script threw");
    assert_eq!(marks(), [&b"outer"[..], b"inner"]);
    last_day(1, 28);
    assert!(elapse(), "nothing is scheduled any more");
    assert_eq!(marks(), [] as [&[u8]; 0]);
}

/// A failed reload of the `NewGRF`s raises the message of its `SlErrorCorrupt` into the slot of
/// the command, which then has thrown.
#[test]
fn a_corrupt_reload_raises_its_message_into_the_slot() {
    #[cfg(test)]
    thread_local! {
        static RAISED: Cell<Option<(Vec<u8>, usize)>> = const { Cell::new(None) };
    }
    #[expect(unsafe_code, reason = "reads the caller's live bytes")]
    extern "C" fn raise_corrupt(message: ByteSpan, exception: *mut c_void) {
        // SAFETY: The span views the caller's bytes.
        let message = unsafe { message.bytes() }.to_vec();
        RAISED.set(Some((message, exception as usize)));
    }
    bind(leak(Services {
        raise_corrupt,
        ..Services::TEST_TABLE
    }));
    let slot = std::ptr::without_provenance_mut(16);
    assert_eq!(game::raise_corrupt(c"Broken GRF", slot), Threw);
    assert_eq!(RAISED.take(), Some((b"Broken GRF".to_vec(), 16)));
}
