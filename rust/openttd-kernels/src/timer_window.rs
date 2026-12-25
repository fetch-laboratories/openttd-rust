/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `timer/timer_window.h` and `.cpp`: `TimerWindow`, the timer that represents the real time,
//! usable for the Window system, with its timer set and `Elapsed`. C++ windows declare every
//! timer.
//!
//! The set is under `timer_manager`'s safety contract. The copy that `Elapsed` makes names timers
//! whose objects live through the pass, as the original's copy of its `std::set` does.

use crate::game_state::GameState;
use crate::timer_game_common::ConsoleException;
use crate::timer_manager::{
    NativeTimer, Period, TimerBinding, Timers, periods_passed, timeout_passed,
};
use std::ffi::c_void;
use std::num::Wrapping;

/// `TimerWindow::TPeriod` and `TimerWindow::TElapsed`: the count of a
/// `std::chrono::milliseconds`.
type Milliseconds = i64;
impl Period for Milliseconds {
    type Key = Self;
    fn key(self) -> Self {
        self
    }
}

/// One timer of a window.
type Timer = NativeTimer<Milliseconds, Wrapping<Milliseconds>>;

/// `TimerManager<TimerWindow>::GetTimers()`.
static TIMERS: GameState<Timers<Milliseconds, Timer>> = GameState::new(Timers::new());

/// `IntervalTimer<TimerWindow>::Elapsed` or `TimeoutTimer<TimerWindow>::Elapsed`: whether the
/// callback returned.
#[expect(unsafe_code, reason = "loads and stores the timer's live members")]
fn timer_elapsed(timer: Timer, delta: Milliseconds, exception: *mut ConsoleException) -> bool {
    let fired = timer.fired();
    // SAFETY: The module's contract: the `fired` of a registered timeout, here and below.
    if !fired.is_null() && unsafe { fired.read() } {
        return true;
    }
    let period = timer.period();
    if period == 0 {
        return true;
    }

    let (delta, period) = (Wrapping(delta), Wrapping(period));
    if fired.is_null() {
        // SAFETY: The module's contract: the storage of a registered timer.
        let count = unsafe { periods_passed(timer.elapsed, delta, period) };
        return count == 0 || timer.callback(count, exception);
    }

    // SAFETY: As above.
    if unsafe { timeout_passed(timer.elapsed, delta, period) } {
        // SAFETY: As above.
        unsafe { fired.write(true) };
        return timer.callback(1, exception);
    }
    true
}

/// `TimerManager<TimerWindow>::Elapsed`: 0 when a callback threw, which ends the pass, with the
/// exception in the slot.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "copies the serialised timer set")]
pub extern "C" fn openttd_rust_window_elapsed(
    delta: Milliseconds,
    exception: *mut ConsoleException,
) -> u8 {
    // Make a temporary copy of the timers, as a timer's callback might add/remove other timers.
    // SAFETY: The module's contract: the borrow of the set ends with the copy.
    let timers: Vec<_> = unsafe { &*TIMERS.get() }.iter().collect();

    u8::from(
        timers
            .into_iter()
            .all(|timer| timer_elapsed(timer, delta, exception)),
    )
}

/// `TimerManager<TimerWindow>::RegisterTimer`.
///
/// # Safety
/// The addresses are the timer's members, which live until it unregisters.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_window_register(
    timer: *const c_void,
    period: *const Milliseconds,
    elapsed: *mut Milliseconds,
    binding: *const TimerBinding,
) {
    // SAFETY: The module's contract: the timer set is serialised.
    unsafe { &mut *TIMERS.get() }.insert_native(NativeTimer::new(
        timer,
        period,
        elapsed.cast(),
        binding,
    ));
}

/// `TimerManager<TimerWindow>::UnregisterTimer`.
///
/// # Safety
/// `period` is the registered timer's live period.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_window_unregister(
    timer: *const c_void,
    period: *const Milliseconds,
) {
    // SAFETY: The module's contract, and this function's for the period.
    unsafe { (*TIMERS.get()).erase(timer as usize, period.read()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer_manager::testing::{TestTimer, on_callback, take};
    use std::cell::Cell;

    type Native = TestTimer<Milliseconds, Milliseconds>;

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        /// The timer a callback registers.
        static ADDED: Cell<*mut Native> = const { Cell::new(std::ptr::null_mut()) };
    }

    /// `RegisterTimer(timer)`.
    #[expect(unsafe_code, reason = "registers a timer the test leaked")]
    fn register(timer: *mut Native) {
        // SAFETY: The leaked timer lives for the test's process.
        unsafe {
            openttd_rust_window_register(
                timer.cast(),
                &raw const (*timer).period,
                &raw mut (*timer).elapsed,
                &raw const (*timer).head.binding,
            );
        }
    }

    /// The pass runs over a copy: a timer that a callback registers behind the current one waits
    /// for the next pass. A timeout is fired before its callback, also when that throws, which
    /// ends the pass.
    #[test]
    fn a_pass_runs_a_copy_of_the_set() {
        let timers: &mut [_] = Box::leak(Box::new([
            Native::interval('a', 2),
            Native::interval('t', 3),
            Native::interval('d', 4),
            Native::interval('l', 5),
        ]));
        timers[1].start_timeout();
        ADDED.set(&raw mut timers[2]);
        for index in [3, 1, 0] {
            register(&raw mut timers[index]);
        }
        on_callback(Some(|name| {
            if name == 'a' && !ADDED.get().is_null() {
                register(ADDED.replace(std::ptr::null_mut()));
            }
            u8::from(name != 't')
        }));

        let elapse = |delta| openttd_rust_window_elapsed(delta, std::ptr::null_mut());
        assert_eq!(elapse(5), 0);
        assert_eq!(take(), [('a', 2, None), ('t', 1, Some(true))]);
        assert_eq!(elapse(5), 1);
        assert_eq!(take(), [('a', 3, None), ('d', 1, None), ('l', 1, None)]);
    }
}
