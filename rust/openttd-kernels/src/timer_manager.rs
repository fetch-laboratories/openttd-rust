/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `timer/timer_manager.h`: the set of registered timers that each clock's `TimerManager` holds
//! ([`Timers`]), and what `timer/timer.h` shares between the clocks that count elapsed time:
//! `TimerGameTick`, `TimerGameRealtime` and `TimerWindow`. Each clock's module holds its set and
//! its `Elapsed`.
//!
//! Safety contract: every timer set is a process-wide static serialised by the game-state mutex.
//! A registered timer's period, elapsed time and binding live at the addresses it registered
//! until it unregisters. Each access to one is a field-sized load or store, and no borrow of a
//! set spans a callback, which may add, change or remove timers.

use crate::timer_game_common::ConsoleException;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::num::Wrapping;
use std::ops::{AddAssign, Bound, SubAssign};

/// `TPeriod`: the period of one clock's timers, which orders them.
pub(crate) trait Period: Copy {
    /// What the set orders its timers by, as the period's `operator <` does.
    type Key: Copy + Ord;
    /// The key of a timer with this period.
    fn key(self) -> Self::Key;
}

/// The place of a timer in its set: `base_timer_sorter` sorts based on the period, smaller first.
/// If the period is the same, it sorts based on the pointer value.
pub(crate) type Place<P> = (<P as Period>::Key, usize);

/// `TimerManager<T>::GetTimers()`: the registered timers of one clock, each with the entry `T`
/// its clock calls it through.
pub(crate) struct Timers<P: Period, T>(BTreeMap<Place<P>, T>);

impl<P: Period, T: Copy> Timers<P, T> {
    /// A set without timers.
    pub(crate) const fn new() -> Self {
        Self(BTreeMap::new())
    }

    /// `GetTimers().insert(&timer)`, for the timer at the address `timer`.
    pub(crate) fn insert(&mut self, timer: usize, period: P, entry: T) {
        self.0.entry((period.key(), timer)).or_insert(entry);
    }

    /// `GetTimers().erase(&timer)`: `period` is the one it registered with.
    pub(crate) fn erase(&mut self, timer: usize, period: P) {
        self.0.remove(&(period.key(), timer));
    }

    /// The entries in the set's order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = T> {
        self.0.values().copied()
    }

    /// The first timer behind `place`, or the first of all: one step of a loop over the live set.
    pub(crate) fn next(&self, place: Option<Place<P>>) -> Option<(Place<P>, T)> {
        let from = place.map_or(Bound::Unbounded, Bound::Excluded);
        let (place, entry) = self.0.range((from, Bound::Unbounded)).next()?;
        Some((*place, *entry))
    }
}

/// What a C++ `IntervalTimer` or `TimeoutTimer` of a clock that counts elapsed time binds once it
/// is constructed (`RustTimerBinding`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TimerBinding {
    /// Calls the callback of the timer at the address with the count of an `IntervalTimer`. It
    /// returns 0 when the callback threw, with the exception in the slot.
    pub invoke: unsafe extern "C" fn(*const c_void, u32, *mut ConsoleException) -> u8,
    /// `TimeoutTimer::fired`, or null for an `IntervalTimer`.
    pub fired: *mut bool,
}

/// One C++ timer of a clock that counts elapsed time: its address and its live members.
pub(crate) struct NativeTimer<P, E> {
    /// The timer.
    timer: *const c_void,
    /// `period`.
    period: *const P,
    /// `storage.elapsed`.
    pub(crate) elapsed: *mut E,
    /// Its binding.
    binding: *const TimerBinding,
}
impl<P, E> Clone for NativeTimer<P, E> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<P, E> Copy for NativeTimer<P, E> {}

impl<P: Period, E> NativeTimer<P, E> {
    /// The timer that registers with these addresses.
    pub(crate) const fn new(
        timer: *const c_void,
        period: *const P,
        elapsed: *mut E,
        binding: *const TimerBinding,
    ) -> Self {
        Self {
            timer,
            period,
            elapsed,
            binding,
        }
    }

    /// `this->period`.
    #[expect(unsafe_code, reason = "a load of the timer's live member")]
    pub(crate) fn period(&self) -> P {
        // SAFETY: The module's contract: a registered timer's period lives.
        unsafe { self.period.read() }
    }

    /// `this->fired` of a `TimeoutTimer`, or null for an `IntervalTimer`.
    #[expect(unsafe_code, reason = "a load of the timer's live member")]
    pub(crate) fn fired(&self) -> *mut bool {
        // SAFETY: The module's contract: a registered timer's binding lives.
        unsafe { (&raw const (*self.binding).fired).read() }
    }

    /// `this->callback(count)`, or `this->callback()` of a `TimeoutTimer`: whether it returned.
    #[expect(unsafe_code, reason = "calls the timer's own trampoline")]
    pub(crate) fn callback(&self, count: u32, exception: *mut ConsoleException) -> bool {
        // SAFETY: The module's contract: a registered timer and its binding live.
        unsafe {
            let invoke = (&raw const (*self.binding).invoke).read();
            invoke(self.timer, count, exception) != 0
        }
    }
}

/// `RegisterTimer`'s insertion of `timer` in `timers`.
impl<P: Period, E> Timers<P, NativeTimer<P, E>> {
    /// Insert a C++ timer at its address.
    pub(crate) fn insert_native(&mut self, timer: NativeTimer<P, E>) {
        self.insert(timer.timer as usize, timer.period(), timer);
    }
}

/// The statements of `IntervalTimer<T>::Elapsed` on the timer's storage: add `delta`, and take off
/// each whole `period`. It returns how many passed.
///
/// # Safety
/// `elapsed` is the live, serialised `storage.elapsed` of a timer.
#[expect(unsafe_code, reason = "loads and stores the timer's live member")]
pub(crate) unsafe fn periods_passed<N>(
    elapsed: *mut Wrapping<N>,
    delta: Wrapping<N>,
    period: Wrapping<N>,
) -> u32
where
    Wrapping<N>: Copy + Ord + AddAssign + SubAssign,
{
    // SAFETY: This function's contract.
    let mut value = unsafe { elapsed.read() };
    value += delta;

    let mut count = 0_u32;
    while value >= period {
        value -= period;
        count = count.wrapping_add(1);
    }
    // SAFETY: As above.
    unsafe { elapsed.write(value) };
    count
}

/// The statements of `TimeoutTimer<T>::Elapsed` on the timer's storage: add `delta`. It returns
/// whether `period` has passed.
///
/// # Safety
/// As [`periods_passed`]'s.
#[expect(unsafe_code, reason = "loads and stores the timer's live member")]
pub(crate) unsafe fn timeout_passed<N>(
    elapsed: *mut Wrapping<N>,
    delta: Wrapping<N>,
    period: Wrapping<N>,
) -> bool
where
    Wrapping<N>: Copy + Ord + AddAssign,
{
    // SAFETY: This function's contract.
    let mut value = unsafe { elapsed.read() };
    value += delta;
    // SAFETY: As above.
    unsafe { elapsed.write(value) };
    value >= period
}

crate::abi::layouts! {
    fn abi_layout;
    "RustTimerBinding" ["clocks"] => TimerBinding { invoke, fired };
}

/// C++ timers of one test, for the three clocks that count elapsed time.
#[cfg(test)]
pub(crate) mod testing {
    use super::{ConsoleException, TimerBinding, c_void};
    use std::cell::{Cell, RefCell};

    /// What the callback reads of a timer, at its address.
    #[repr(C)]
    pub(crate) struct Head {
        /// The name the log gives the timer.
        name: char,
        /// The timer's binding.
        pub(crate) binding: TimerBinding,
    }
    /// A C++ `IntervalTimer` or `TimeoutTimer` with the period `P` and elapsed time `E`.
    #[repr(C)]
    pub(crate) struct TestTimer<P, E> {
        /// Its name and binding.
        pub(crate) head: Head,
        /// `period`.
        pub(crate) period: P,
        /// `storage.elapsed`.
        pub(crate) elapsed: E,
        /// `fired` of a `TimeoutTimer`.
        pub(crate) fired: bool,
    }
    impl<P, E: Default> TestTimer<P, E> {
        /// `IntervalTimer(period, callback)`, not registered.
        pub(crate) fn interval(name: char, period: P) -> Self {
            Self {
                head: Head {
                    name,
                    binding: TimerBinding {
                        invoke,
                        fired: std::ptr::null_mut(),
                    },
                },
                period,
                elapsed: E::default(),
                fired: false,
            }
        }
        /// Make the timer a started `TimeoutTimer`; it does not move afterwards.
        pub(crate) fn start_timeout(&mut self) {
            self.head.binding.fired = &raw mut self.fired;
        }
    }

    /// A callback of a test: 1, or 0 for one that throws.
    type Action = fn(char) -> u8;
    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        static LOG: RefCell<Vec<(char, u32, Option<bool>)>> = const { RefCell::new(Vec::new()) };
        static ACTION: Cell<Option<Action>> = const { Cell::new(None) };
    }
    /// Have the callbacks run `action` with their timer's name, after their entry in the log.
    pub(crate) fn on_callback(action: Option<Action>) {
        ACTION.set(action);
    }
    /// The callbacks since the last call: the timer's name, the count, and a timeout's `fired`
    /// as the callback saw it.
    pub(crate) fn take() -> Vec<(char, u32, Option<bool>)> {
        LOG.take()
    }
    #[expect(unsafe_code, reason = "reads the live timer the test registered")]
    extern "C" fn invoke(timer: *const c_void, count: u32, _: *mut ConsoleException) -> u8 {
        // SAFETY: The registered address is a live `TestTimer`, which begins with its `Head`.
        let (name, fired) = unsafe {
            let head = &*timer.cast::<Head>();
            let fired = head.binding.fired;
            (head.name, (!fired.is_null()).then(|| fired.read()))
        };
        LOG.with_borrow_mut(|log| log.push((name, count, fired)));
        ACTION.get().map_or(1, |action| action(name))
    }
}
