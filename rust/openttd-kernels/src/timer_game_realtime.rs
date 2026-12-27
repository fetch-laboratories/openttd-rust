/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `timer/timer_game_realtime.h` and `.cpp`: `TimerGameRealtime`, the timer that represents real
//! time for game-related purposes, with its timer set and `Elapsed`.
//!
//! For pausing, there are several modes:
//! - Continue to tick during pause ([`PeriodFlags::ALWAYS`]).
//! - Stop ticking when paused ([`PeriodFlags::UNPAUSED`]).
//! - Only tick when unpaused or when there was a Command executed recently (recently: since last
//!   autosave) ([`PeriodFlags::AUTOSAVE`]).
//!
//! The lowest possible interval is 1ms, although realistic the lowest interval is 27ms. This
//! timer is only updated when the game-thread makes a tick, which happens every 27ms. Callbacks
//! are executed in the game-thread. Every timer is an [`IntervalTimer`] or a C++ one: C++ refuses to
//! compile a `TimeoutTimer<TimerGameRealtime>`, which the original never constructs.
//!
//! The set is under `timer_manager`'s safety contract.

use crate::game_state::GameState;
use crate::openttd::PauseMode;
use crate::session::pause_mode;
use crate::timer_game_common::ConsoleException;
use crate::timer_manager::{NativeTimer, Period, TimerBinding, Timers, periods_passed};
use std::ffi::c_void;
use std::num::Wrapping;

/// `TimerGameRealtime::PeriodFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PeriodFlags(u8);
impl PeriodFlags {
    /// Always run, even when paused.
    #[cfg(test)]
    pub const ALWAYS: Self = Self(0);
    /// Only run when not paused.
    pub const UNPAUSED: Self = Self(1);
    /// Only run when not paused or there was a Command executed recently.
    pub const AUTOSAVE: Self = Self(2);
}

/// `TimerGameRealtime::TElapsed`: the count of a `std::chrono::milliseconds`.
pub type TElapsed = i64;

/// `TimerGameRealtime::TPeriod`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TPeriod {
    /// `period`.
    pub period: TElapsed,
    /// `flag`.
    pub flag: PeriodFlags,
}
impl Period for TPeriod {
    type Key = (PeriodFlags, TElapsed);
    fn key(self) -> Self::Key {
        (self.flag, self.period)
    }
}

/// `TimerManager<TimerGameRealtime>::GetTimers()`.
static TIMERS: GameState<Timers<TPeriod, NativeTimer<TPeriod, Wrapping<TElapsed>>>> =
    GameState::new(Timers::new());

/// An `IntervalTimer<TimerGameRealtime>` that Rust declares: a static, which the set holds from its
/// registration to the end of the process.
pub(crate) struct IntervalTimer {
    /// `period`.
    period: GameState<TPeriod>,
    /// `storage.elapsed`.
    elapsed: GameState<TElapsed>,
    /// `callback`.
    binding: TimerBinding,
}
// SAFETY: The binding's null pointer names no memory, and the game-state mutex serialises the
// other members.
#[expect(unsafe_code, reason = "a static whose binding holds a null pointer")]
unsafe impl Sync for IntervalTimer {}
impl IntervalTimer {
    /// Create a new interval timer: `callback` is called, with how many passed, when `interval`
    /// has. It returns 0 when an exception, which the slot then holds, stopped it.
    pub(crate) const fn new(
        interval: TPeriod,
        callback: unsafe extern "C" fn(*const c_void, u32, *mut ConsoleException) -> u8,
    ) -> Self {
        Self {
            period: GameState::new(interval),
            elapsed: GameState::new(0),
            binding: TimerBinding {
                invoke: callback,
                fired: std::ptr::null_mut(),
            },
        }
    }

    /// `TimerManager<TimerGameRealtime>::RegisterTimer(*this)`.
    #[expect(unsafe_code, reason = "registers this static's own members")]
    pub(crate) fn register(&'static self) {
        // SAFETY: The members of a static live for the process.
        unsafe {
            register_timer(
                std::ptr::from_ref(self).cast(),
                self.period.get(),
                self.elapsed.get(),
                &raw const self.binding,
            );
        }
    }

    /// `SetInterval`: set a new interval for the timer. `reset` is whether to reset the timer to
    /// zero.
    #[expect(unsafe_code, reason = "stores to the serialised members")]
    pub(crate) fn set_interval(&'static self, interval: TPeriod, reset: bool) {
        // SAFETY: The registered timer's live period; both members are serialised, and the timer
        // is in no set while its period changes.
        unsafe {
            unregister_timer(std::ptr::from_ref(self).cast(), self.period.get());
            self.period.get().write(interval);
        }
        self.register();
        if reset {
            // SAFETY: As above.
            unsafe { self.elapsed.get().write(0) };
        }
    }
}

/// Whether the game's pause stops a timer with this flag.
fn paused(flag: PeriodFlags) -> bool {
    let pause = pause_mode();
    (flag == PeriodFlags::AUTOSAVE && pause.any() && !pause.test(PauseMode::CommandDuringPause))
        || (flag == PeriodFlags::UNPAUSED && pause.any())
}

/// `TimerManager<TimerGameRealtime>::Elapsed`, with `IntervalTimer<TimerGameRealtime>::Elapsed`
/// of each timer: false when a callback threw, which ends the pass. A timer that a callback
/// registers behind the current one runs in the same pass.
#[expect(
    unsafe_code,
    reason = "borrows the serialised timer set for each step, and a timer's live storage"
)]
pub(crate) fn elapsed(delta: TElapsed, exception: *mut ConsoleException) -> bool {
    let mut place = None;
    // SAFETY: The module's contract: the borrow of the set ends before the callback.
    while let Some((next, timer)) = unsafe { &*TIMERS.get() }.next(place) {
        place = Some(next);

        let period = timer.period();
        if period.period == 0 || paused(period.flag) {
            continue;
        }

        // SAFETY: The module's contract: the storage of a registered timer.
        let count =
            unsafe { periods_passed(timer.elapsed, Wrapping(delta), Wrapping(period.period)) };
        if count > 0 && !timer.callback(count, exception) {
            return false;
        }
    }

    true
}

/// `TimerManager<TimerGameRealtime>::RegisterTimer`.
///
/// # Safety
/// The addresses are the timer's members, which live until it unregisters.
#[expect(unsafe_code, reason = "borrows the serialised timer set for the call")]
unsafe fn register_timer(
    timer: *const c_void,
    period: *const TPeriod,
    elapsed: *mut TElapsed,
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

/// [`register_timer`] for a C++ timer.
///
/// # Safety
/// As [`register_timer`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live timer")]
pub unsafe extern "C" fn openttd_rust_realtime_register(
    timer: *const c_void,
    period: *const TPeriod,
    elapsed: *mut TElapsed,
    binding: *const TimerBinding,
) {
    // SAFETY: This function's contract.
    unsafe { register_timer(timer, period, elapsed, binding) };
}

/// `TimerManager<TimerGameRealtime>::UnregisterTimer`.
///
/// # Safety
/// `period` is the registered timer's live period.
#[expect(unsafe_code, reason = "borrows the serialised timer set for the call")]
unsafe fn unregister_timer(timer: *const c_void, period: *const TPeriod) {
    // SAFETY: The module's contract, and this function's for the period.
    unsafe { (*TIMERS.get()).erase(timer as usize, period.read()) };
}

/// [`unregister_timer`] for a C++ timer.
///
/// # Safety
/// As [`unregister_timer`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live timer")]
pub unsafe extern "C" fn openttd_rust_realtime_unregister(
    timer: *const c_void,
    period: *const TPeriod,
) {
    // SAFETY: This function's contract.
    unsafe { unregister_timer(timer, period) };
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRealtimePeriod" ["clocks"] => TPeriod { period, flag };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openttd::PauseModes;
    use crate::timer_manager::testing::{TestTimer, take};

    /// `ALWAYS` runs in every pause and `UNPAUSED` in none. `AUTOSAVE` runs in a pause only once
    /// a command ran during it. A timer that the pause stops adds no time.
    #[test]
    #[expect(
        unsafe_code,
        reason = "registers timers that live for the test's process"
    )]
    fn each_flag_follows_the_pause() {
        let timers = [
            ('n', PeriodFlags::ALWAYS),
            ('u', PeriodFlags::UNPAUSED),
            ('s', PeriodFlags::AUTOSAVE),
        ]
        .map(|(name, flag)| TestTimer::<_, TElapsed>::interval(name, TPeriod { period: 10, flag }));
        for timer in Box::leak(Box::new(timers)) {
            // SAFETY: The leaked timer lives for the test's process.
            unsafe {
                openttd_rust_realtime_register(
                    (&raw const *timer).cast(),
                    &raw const timer.period,
                    &raw mut timer.elapsed,
                    &raw const timer.head.binding,
                );
            }
        }

        let normal = PauseModes::from_element(PauseMode::Normal);
        let mut command = normal;
        command.set(PauseMode::CommandDuringPause);
        for (pause, runs) in [
            (PauseModes::default(), "nus"),
            (normal, "n"),
            (command, "ns"),
            (PauseModes::default(), "nus"),
        ] {
            crate::session::set_pause_mode(pause);
            assert!(elapsed(10, std::ptr::null_mut()));
            let ran: String = take()
                .into_iter()
                .map(|(name, count, _)| {
                    assert_eq!(count, 1, "{name}");
                    name
                })
                .collect();
            assert_eq!(ran, runs);
        }
    }
}
