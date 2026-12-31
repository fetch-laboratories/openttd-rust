/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `timer/timer_window.h` and `.cpp`: `TimerWindow`, the timer that represents the real time,
//! usable for the Window system, with its timer set and `Elapsed`.
//!
//! The original's set sorts timers by period, then by address: its static timers lie before those
//! of windows, which are on the heap. Here the second key is a [`Place`], as Rust may lay out a
//! window in any order. Among windows the original's order is the allocator's.
//!
//! The set is under `timer_manager`'s safety contract. A pass runs over a copy of it, as a
//! callback might add or remove timers. The copy names C++ timers whose objects live through the
//! pass, as the original's does; a timer of a Rust window that ended meanwhile is left out.

use crate::game_state::GameState;
use crate::timer_manager::{NativeTimer, TimerBinding, periods_passed, timeout_passed};
use crate::window::update::CORE_TIMERS;
use crate::window_gui::WindowRef;
use std::cell::Cell;
use std::ffi::c_void;
use std::num::Wrapping;
use std::rc::{Rc, Weak};

/// `TimerWindow::TPeriod` and `TimerWindow::TElapsed`: the count of a
/// `std::chrono::milliseconds`.
pub type Milliseconds = i64;
impl crate::timer_manager::Period for Milliseconds {
    type Key = Self;
    fn key(self) -> Self {
        self
    }
}

/// `TIMER_BLINK_INTERVAL`: interval used by blinking interface elements.
pub const TIMER_BLINK_INTERVAL: Milliseconds = 450;

/// Where a timer stands among those with its period.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// A timer of the window system, by its place in [`CORE_TIMERS`].
    Core(usize),
    /// A timer of a Rust window, by its age.
    Rust(u64),
    /// A timer of C++, by its address.
    Native(usize),
}

/// One timer of the set.
#[derive(Clone)]
enum Timer {
    Core(&'static CoreTimer),
    CoreTimeout(&'static CoreTimeout),
    Rust(Weak<dyn WindowTimer>),
    Native(NativeTimer<Milliseconds, Wrapping<Milliseconds>>),
}

/// What the set sorts a timer by: its period, then its place.
type Key = (Milliseconds, Place);

/// `TimerManager<TimerWindow>::GetTimers()`: the timers, sorted by their keys. Every frame copies
/// them, and few windows have one, so they lie in a row.
struct TimerSet {
    timers: Vec<(Key, Timer)>,
    /// Whether the timers of the window system are among them.
    has_core_timers: bool,
}

impl TimerSet {
    /// Where a key is, or would be.
    fn find(&self, key: Key) -> Result<usize, usize> {
        self.timers.binary_search_by_key(&key, |&(key, _)| key)
    }

    /// `insert`, which leaves a timer that is there.
    fn insert(&mut self, key: Key, timer: Timer) {
        if let Err(place) = self.find(key) {
            self.timers.insert(place, (key, timer));
        }
    }

    /// `erase`.
    fn erase(&mut self, key: Key) {
        if let Ok(place) = self.find(key) {
            self.timers.remove(place);
        }
    }

    /// The original's static timers register before `main`; here nothing runs before it.
    #[cold]
    fn insert_core_timers(&mut self) {
        for (place, timer) in CORE_TIMERS.iter().enumerate() {
            self.insert((timer.period, Place::Core(place)), Timer::Core(timer));
        }
        let timeout = &crate::network_content::REQUEST_QUEUE_TIMEOUT;
        let key = (timeout.period, Place::Core(CORE_TIMERS.len()));
        self.insert(key, Timer::CoreTimeout(timeout));
        self.has_core_timers = true;
    }
}

static TIMERS: GameState<TimerSet> = GameState::new(TimerSet {
    timers: Vec::new(),
    has_core_timers: false,
});

/// The set, for a call that runs no callback.
#[expect(unsafe_code, reason = "borrows the serialised timer set")]
fn with_timers<R>(action: impl FnOnce(&mut TimerSet) -> R) -> R {
    // SAFETY: The module's contract: the borrow ends with the closure, which runs no callback.
    action(unsafe { &mut *TIMERS.get() })
}

/// An `IntervalTimer<TimerWindow>` of the window system.
pub(crate) struct CoreTimer {
    /// The interval between each callback.
    period: Milliseconds,
    /// The storage of the timer.
    elapsed: GameState<Wrapping<Milliseconds>>,
    /// The callback, which gets the number of intervals that passed.
    callback: fn(u32),
}

impl CoreTimer {
    /// `IntervalTimer(interval, callback)`.
    pub(crate) const fn new(interval: Milliseconds, callback: fn(u32)) -> Self {
        Self {
            period: interval,
            elapsed: GameState::new(Wrapping(0)),
            callback,
        }
    }
}

/// A `TimeoutTimer<TimerWindow>` that is a static: it fires once after each reset.
pub(crate) struct CoreTimeout {
    /// The timeout before the callback.
    period: Milliseconds,
    /// The storage of the timer.
    elapsed: GameState<Wrapping<Milliseconds>>,
    /// Whether the timeout has occurred.
    fired: GameState<bool>,
    /// The callback.
    callback: fn(),
}

impl CoreTimeout {
    /// `TimeoutTimer(timeout, callback)`: it starts aborted.
    pub(crate) const fn new(timeout: Milliseconds, callback: fn()) -> Self {
        Self {
            period: timeout,
            elapsed: GameState::new(Wrapping(0)),
            fired: GameState::new(true),
            callback,
        }
    }

    /// `Reset()`: reset the timer, so it will fire again after the timeout.
    #[expect(unsafe_code, reason = "stores to the timer's own storage")]
    pub(crate) fn reset(&self) {
        // SAFETY: The module's contract; two stores.
        unsafe {
            self.fired.get().write(false);
            self.elapsed.get().write(Wrapping(0));
        }
    }

    /// `Elapsed(delta)`.
    #[expect(unsafe_code, reason = "loads and stores of the timer's own storage")]
    fn elapsed(&self, delta: Milliseconds) {
        // SAFETY: The module's contract; one load.
        if unsafe { self.fired.get().read() } {
            return;
        }
        let (delta, period) = (Wrapping(delta), Wrapping(self.period));
        // SAFETY: The module's contract: only this pass uses the storage.
        if unsafe { timeout_passed(self.elapsed.get(), delta, period) } {
            // SAFETY: The module's contract; one store, before the callback, which may reset it.
            unsafe { self.fired.get().write(true) };
            (self.callback)();
        }
    }
}

/// How many timers of Rust windows there have been.
static SERIAL: GameState<u64> = GameState::new(0);

/// The place of a new timer of a Rust window among those with its period.
#[expect(unsafe_code, reason = "a load and a store of the module's static")]
fn next_serial() -> u64 {
    // SAFETY: The module's contract.
    unsafe {
        let serial = SERIAL.get().read();
        SERIAL.get().write(serial + 1);
        serial
    }
}

/// The callback of a timer of a Rust window, whose state is `T`.
enum Callback<T> {
    /// That of an `IntervalTimer`, which gets the number of intervals that passed.
    Interval(fn(&T, WindowRef, u32)),
    /// That of a `TimeoutTimer`.
    Timeout(fn(&T, WindowRef)),
}

/// The state of a Rust window, which the callbacks of its timers get.
pub trait WindowState: Sized + 'static {
    /// Run an action on the state of a window, which is of this type.
    fn with_state(w: WindowRef, action: impl FnOnce(&Self));
}

/// `BaseTimer<TimerWindow>` of a Rust window: it is in the set from its start until it is dropped.
struct BaseTimer<T: WindowState> {
    /// The place among the timers with its period.
    serial: u64,
    /// The window.
    w: WindowRef,
    /// The period of the timer.
    period: Cell<Milliseconds>,
    /// The storage of the timer.
    elapsed: Cell<Wrapping<Milliseconds>>,
    /// Whether the timeout has occurred.
    fired: Cell<bool>,
    /// The callback.
    callback: Callback<T>,
}

/// A timer of a Rust window, whatever its state.
trait WindowTimer {
    /// `Elapsed(delta)`.
    fn elapsed(&self, delta: Milliseconds);
}

impl<T: WindowState> WindowTimer for BaseTimer<T> {
    #[expect(unsafe_code, reason = "changes the timer's own cell")]
    fn elapsed(&self, delta: Milliseconds) {
        let period = self.period.get();
        match self.callback {
            Callback::Interval(callback) => {
                if period == 0 {
                    return;
                }
                let elapsed = self.elapsed.as_ptr();
                // SAFETY: The cell lives, and nothing else uses it during the call.
                let count = unsafe { periods_passed(elapsed, Wrapping(delta), Wrapping(period)) };
                if count > 0 {
                    T::with_state(self.w, |this| callback(this, self.w, count));
                }
            }
            Callback::Timeout(callback) => {
                if self.fired.get() || period == 0 {
                    return;
                }
                let elapsed = self.elapsed.as_ptr();
                // SAFETY: As above.
                if unsafe { timeout_passed(elapsed, Wrapping(delta), Wrapping(period)) } {
                    self.fired.set(true);
                    T::with_state(self.w, |this| callback(this, self.w));
                }
            }
        }
    }
}

impl<T: WindowState> BaseTimer<T> {
    /// Make a timer and put it in the set.
    fn register(
        w: WindowRef,
        period: Milliseconds,
        fired: bool,
        callback: Callback<T>,
    ) -> Rc<Self> {
        let timer = Rc::new(Self {
            serial: next_serial(),
            w,
            period: Cell::new(period),
            elapsed: Cell::new(Wrapping(0)),
            fired: Cell::new(fired),
            callback,
        });
        timer.enter();
        timer
    }

    /// `RegisterTimer`.
    fn enter(self: &Rc<Self>) {
        let timer: Weak<dyn WindowTimer> = Rc::<Self>::downgrade(self);
        let key = (self.period.get(), Place::Rust(self.serial));
        with_timers(|timers| timers.insert(key, Timer::Rust(timer)));
    }

    /// `UnregisterTimer`.
    fn leave(&self) {
        let key = (self.period.get(), Place::Rust(self.serial));
        with_timers(|timers| timers.erase(key));
    }

    /// `ChangeRegisteredTimerPeriod`.
    fn change_period(self: &Rc<Self>, period: Milliseconds) {
        self.leave();
        self.period.set(period);
        self.enter();
    }
}

impl<T: WindowState> Drop for BaseTimer<T> {
    fn drop(&mut self) {
        self.leave();
    }
}

/// `IntervalTimer<TimerWindow>` of a Rust window: a timer that fires every interval, and will
/// continue to do so until it is dropped, with the state of the window that holds it.
pub struct IntervalTimer<T: WindowState> {
    /// Holds the timer in the set.
    _timer: Rc<BaseTimer<T>>,
}

impl<T: WindowState> std::fmt::Debug for IntervalTimer<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IntervalTimer").finish_non_exhaustive()
    }
}

impl<T: WindowState> IntervalTimer<T> {
    /// Create a new interval timer of a window. `interval` is the interval between each callback.
    pub fn new(w: WindowRef, interval: Milliseconds, callback: fn(&T, WindowRef, u32)) -> Self {
        let callback = Callback::Interval(callback);
        Self {
            _timer: BaseTimer::register(w, interval, false, callback),
        }
    }
}

/// `TimeoutTimer<TimerWindow>` of a Rust window: a timer that will only fire once, unless it is
/// reset.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "#1508 to #1519: six windows with a timeout")
)]
pub(crate) struct TimeoutTimer<T: WindowState>(Rc<BaseTimer<T>>);

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "#1508 to #1519: six windows with a timeout")
)]
impl<T: WindowState> TimeoutTimer<T> {
    /// Create a new timeout timer of a window. By default the timeout starts aborted; you will
    /// have to call [`Self::reset`] before it starts, unless `start` is set.
    pub(crate) fn new(
        w: WindowRef,
        timeout: Milliseconds,
        callback: fn(&T, WindowRef),
        start: bool,
    ) -> Self {
        let callback = Callback::Timeout(callback);
        Self(BaseTimer::register(w, timeout, !start, callback))
    }

    /// `Reset()`: reset the timer, so it will fire again after the timeout.
    pub(crate) fn reset(&self) {
        self.0.fired.set(false);
        self.0.elapsed.set(Wrapping(0));
    }

    /// `Reset(timeout)`: as [`Self::reset`], with a new timeout for the next trigger.
    pub(crate) fn reset_to(&self, timeout: Milliseconds) {
        self.0.change_period(timeout);
        self.reset();
    }

    /// `Abort`: abort the timer so it doesn't fire if it hasn't yet.
    pub(crate) fn abort(&self) {
        self.0.fired.set(true);
    }

    /// `HasFired`: check whether the timeout occurred.
    pub(crate) fn has_fired(&self) -> bool {
        self.0.fired.get()
    }
}

/// `IntervalTimer<TimerWindow>::Elapsed` or `TimeoutTimer<TimerWindow>::Elapsed` of a C++ timer.
/// A callback that throws ends the game: nothing in the original catches it.
#[expect(unsafe_code, reason = "loads and stores the timer's live members")]
fn native_elapsed(timer: NativeTimer<Milliseconds, Wrapping<Milliseconds>>, delta: Milliseconds) {
    let fired = timer.fired();
    // SAFETY: The module's contract: the `fired` of a registered timeout, here and below.
    if !fired.is_null() && unsafe { fired.read() } {
        return;
    }
    let period = timer.period();
    if period == 0 {
        return;
    }

    let (delta, period) = (Wrapping(delta), Wrapping(period));
    if fired.is_null() {
        // SAFETY: The module's contract: the storage of a registered timer.
        let count = unsafe { periods_passed(timer.elapsed, delta, period) };
        if count > 0 {
            timer.callback(count, std::ptr::null_mut());
        }
        return;
    }

    // SAFETY: As above.
    if unsafe { timeout_passed(timer.elapsed, delta, period) } {
        // SAFETY: As above.
        unsafe { fired.write(true) };
        timer.callback(1, std::ptr::null_mut());
    }
}

/// `TimerManager<TimerWindow>::Elapsed`: called when time for this timer elapsed.
#[expect(
    unsafe_code,
    reason = "changes the storage of a timer of the window system"
)]
pub(crate) fn elapsed(delta: Milliseconds) {
    // Make a temporary copy of the timers, as a timer's callback might add/remove other timers.
    let timers = with_timers(|timers| {
        if !timers.has_core_timers {
            timers.insert_core_timers();
        }
        timers.timers.clone()
    });

    for (_, timer) in timers {
        match timer {
            Timer::Core(timer) => {
                let (delta, period) = (Wrapping(delta), Wrapping(timer.period));
                // SAFETY: The module's contract: only this pass uses the storage.
                let count = unsafe { periods_passed(timer.elapsed.get(), delta, period) };
                if count > 0 {
                    (timer.callback)(count);
                }
            }
            Timer::CoreTimeout(timer) => timer.elapsed(delta),
            Timer::Rust(timer) => {
                if let Some(timer) = timer.upgrade() {
                    timer.elapsed(delta);
                }
            }
            Timer::Native(timer) => native_elapsed(timer, delta),
        }
    }
}

/// `TimerManager<TimerWindow>::Elapsed`, for the content server's scenario.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_elapsed(delta: Milliseconds) {
    elapsed(delta);
}

/// `TimerManager<TimerWindow>::RegisterTimer`.
///
/// # Safety
/// The addresses are the timer's members, which live until it unregisters.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's timer")]
pub unsafe extern "C" fn openttd_rust_window_register(
    timer: *const c_void,
    period: *const Milliseconds,
    elapsed: *mut Milliseconds,
    binding: *const TimerBinding,
) {
    let native = NativeTimer::new(timer, period, elapsed.cast(), binding);
    let key = (native.period(), Place::Native(timer.addr()));
    with_timers(|timers| timers.insert(key, Timer::Native(native)));
}

/// `TimerManager<TimerWindow>::UnregisterTimer`.
///
/// # Safety
/// `period` is the registered timer's live period.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's timer")]
pub unsafe extern "C" fn openttd_rust_window_unregister(
    timer: *const c_void,
    period: *const Milliseconds,
) {
    // SAFETY: This function's contract.
    let key = (unsafe { period.read() }, Place::Native(timer.addr()));
    with_timers(|timers| timers.erase(key));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry_type::Rect;
    use crate::timer_manager::testing::{TestTimer, on_callback, take};
    use crate::window_func::testing::{NO_HANDLER, open_window};
    use crate::window_gui::{WindowHandlerTable, WindowRecord};
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::RefCell;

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
    /// for the next pass. A timeout is fired before its callback.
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
            1
        }));

        elapsed(5);
        let first = [('a', 2, None), ('t', 1, Some(true)), ('l', 1, None)];
        assert_eq!(take(), first);
        elapsed(5);
        let second = [('a', 3, None), ('d', 1, None), ('l', 1, None)];
        assert_eq!(take(), second);
    }

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        /// What fired, in order.
        static FIRED: RefCell<String> = const { RefCell::new(String::new()) };
    }
    fn log(name: char) {
        FIRED.with_borrow_mut(|fired| fired.push(name));
    }
    /// What fires in a pass.
    fn pass(delta: Milliseconds) -> String {
        elapsed(delta);
        FIRED.take()
    }

    /// The state of a window whose timers log a letter.
    struct Letter(char);
    impl WindowState for Letter {
        fn with_state(w: WindowRef, action: impl FnOnce(&Self)) {
            let name = u8::try_from(w.window_number().base()).unwrap();
            action(&Self(name.into()));
        }
    }
    /// A window that is not open, whose number is a letter.
    fn window(name: char) -> WindowRef {
        let record = WindowRecord::new(&raw const NO_HANDLER, std::ptr::null_mut());
        let w = WindowRef::new(Box::leak(Box::new(record)));
        w.set_window_number(WindowNumber::from_base(u32::from(name).cast_signed()));
        w
    }
    fn interval(name: char, period: Milliseconds) -> IntervalTimer<Letter> {
        IntervalTimer::new(window(name), period, |this, _, _| log(this.0))
    }

    /// The mouse loop of a window is in `window_interval`; by then `white_border_interval` has
    /// counted down.
    extern "C" fn on_mouse_loop(w: *mut WindowRecord) {
        log(if WindowRef::new(w).white_border_timer() == 2 {
            'c'
        } else {
            '?'
        });
    }
    static CORE: WindowHandlerTable = WindowHandlerTable {
        on_mouse_loop,
        ..WindowHandlerTable::TEST_TABLE
    };

    /// Timers with one period fire as the original's do by their addresses: those of the window
    /// system, then those of windows, here the Rust ones by age before the C++ ones.
    #[test]
    fn timers_of_one_period_keep_the_order_of_the_original() {
        on_callback(Some(|name| {
            log(name);
            1
        }));
        register(Box::leak(Box::new(Native::interval('n', 30))));
        let (older, _younger) = (interval('r', 30), interval('s', 30));
        crate::console::bind(&crate::console::Services::TEST_TABLE);
        let place = Rect {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        let number = WindowNumber::from_base(0);
        let w = open_window(WindowClass::WC_TOWN_VIEW, number, place, None, &CORE);
        w.set_white_border();

        assert_eq!(pass(30), "crsn");
        drop(older);
        assert_eq!(pass(30), "?sn");
    }

    /// A timeout fires once after it was started, and not after it was aborted.
    #[test]
    fn a_timeout_fires_once() {
        let w = window('t');
        let timeout = TimeoutTimer::<Letter>::new(w, 5, |this, _| log(this.0), false);
        assert_eq!((pass(5), timeout.has_fired()), (String::new(), true));
        timeout.reset();
        assert_eq!((pass(4), timeout.has_fired()), (String::new(), false));
        assert_eq!((pass(1), timeout.has_fired()), ("t".to_owned(), true));
        timeout.reset_to(7);
        assert_eq!(pass(6), "");
        timeout.abort();
        assert_eq!(pass(6), "");
    }
}
