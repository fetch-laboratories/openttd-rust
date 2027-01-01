/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `timer/timer_game_tick.h` and `.cpp`: `TimerGameTick`, the timer that represents the
//! game-ticks and pauses when the game is paused, with its timer set and `Elapsed`, and the
//! constants of the class `Ticks`, which this module stands for. Callbacks are executed in the
//! game-thread.
//!
//! The set holds the timers C++ registers and the two that Rust declares ([`TimeoutTimer`]).
//! C++ reads and writes the counter in place. The game-state mutex serializes every access, and
//! no reference to the static is formed: each access is field-sized loads and stores. The set is
//! under `timer_manager`'s safety contract.

use crate::game_state::GameState;
use crate::gfx_type::MILLISECONDS_PER_TICK;
use crate::services_assert::native_assert;
use crate::session::{Outcome, Session, complete};
use crate::timer_game_common::ConsoleException;
use crate::timer_manager::{
    NativeTimer, Period, TimerBinding, Timers, periods_passed, timeout_passed,
};
use crate::timer_window::WindowState;
use crate::window_gui::WindowRef;
use std::ffi::c_void;
use std::num::Wrapping;
use std::rc::Rc;

/// `TimerGameTick::Ticks`: the type to store ticks in.
pub type Ticks = i32;
/// `TimerGameTick::TickCounter`: the type that the tick counter is stored in.
pub type TickCounter = u64;

/// `TimerGameTick::counter`: monotonic counter, in ticks, since start of game.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(export_name = "_rust_tick_counter")]
static COUNTER: GameState<TickCounter> = GameState::new(0);

/// `TimerGameTick::counter`, read at the original's observation point.
#[expect(unsafe_code, reason = "a field-sized load of the process-wide static")]
#[must_use]
pub fn tick_counter() -> TickCounter {
    // SAFETY: The module's contract.
    unsafe { COUNTER.get().read() }
}

/// `TimerGameTick::counter = counter`.
#[expect(unsafe_code, reason = "a field-sized store of the process-wide static")]
pub(crate) fn set_tick_counter(counter: TickCounter) {
    // SAFETY: The module's contract.
    unsafe { COUNTER.get().write(counter) };
}

/// `&TimerGameTick::counter`, for the save chunks that load and store it in place.
pub(crate) fn tick_counter_address() -> *mut TickCounter {
    COUNTER.get()
}

/// `TimerGameTick::Priority`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Priority(u8);
impl Priority {
    /// These timers can be executed in any order; the order is not relevant.
    pub const NONE: Self = Self(0);

    // For all other priorities, the order is important. For safety, you can only setup a single
    // timer on a single priority.
    /// `COMPETITOR_TIMEOUT`.
    pub const COMPETITOR_TIMEOUT: Self = Self(1);
}

/// `TimerGameTick::TPeriod`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TPeriod {
    /// `priority`.
    pub priority: Priority,
    /// `value`.
    pub value: u32,
}
impl TPeriod {
    /// `TPeriod(priority, value)`.
    #[must_use]
    pub const fn new(priority: Priority, value: u32) -> Self {
        Self { priority, value }
    }
}
impl Period for TPeriod {
    type Key = (Priority, u32);

    /// Sort by priority before value, such that changes in value for priorities other than `NONE`
    /// do not change the container order. A load writes the value of such a period in place, so
    /// its key leaves the value out; `Validate` allows one timer on each of these priorities,
    /// which leaves nothing for the value to order.
    fn key(self) -> Self::Key {
        let value = if self.priority == Priority::NONE {
            self.value
        } else {
            0
        };
        (self.priority, value)
    }
}

/// `TimerGameTick::TElapsed`.
pub type TElapsed = u32;

/// A `TimeoutTimer<TimerGameTick>` that Rust declares: a timeout timer will fire once after the
/// interval. You can reset it to fire again. It is a static, in the timer set from the set's
/// first use, and its callback takes the session whose state loop runs it.
pub(crate) struct TimeoutTimer {
    /// The members a savegame holds.
    state: GameState<TimeoutState>,
    /// `callback`.
    callback: fn(&Session<'_>) -> Outcome,
}
/// The public members of `TimeoutTimer<TimerGameTick>`.
struct TimeoutState {
    /// `period`: the period of the timer.
    period: TPeriod,
    /// `storage.elapsed`.
    elapsed: Wrapping<TElapsed>,
    /// `fired`: whether the timeout has occurred.
    fired: bool,
}

impl TimeoutTimer {
    /// Create a new timeout timer. The timeout starts aborted; you will have to call
    /// [`Self::reset`] before it starts.
    pub(crate) const fn new(timeout: TPeriod, callback: fn(&Session<'_>) -> Outcome) -> Self {
        Self {
            state: GameState::new(TimeoutState {
                period: timeout,
                elapsed: Wrapping(0),
                fired: true,
            }),
            callback,
        }
    }

    /// The timer's address, by which the set orders and finds it.
    fn address(&'static self) -> usize {
        std::ptr::from_ref(self) as usize
    }
}

#[expect(
    unsafe_code,
    reason = "field-sized loads and stores of the serialised statics"
)]
impl TimeoutTimer {
    /// `this->period`.
    fn period(&self) -> TPeriod {
        // SAFETY: The module's contract; one load.
        unsafe { (&raw const (*self.state.get()).period).read() }
    }

    /// `&period.value`, for the savegame and the loads that write it in place.
    pub(crate) fn period_value(&self) -> *mut u32 {
        // SAFETY: A place in the static; nothing is loaded.
        unsafe { &raw mut (*self.state.get()).period.value }
    }

    /// `&storage.elapsed`, for the savegame and the loads that write it in place.
    pub(crate) fn elapsed(&self) -> *mut Wrapping<TElapsed> {
        // SAFETY: As `period_value`.
        unsafe { &raw mut (*self.state.get()).elapsed }
    }

    /// `&fired`, for the savegame and the loads that write it in place.
    pub(crate) fn fired(&self) -> *mut bool {
        // SAFETY: As `period_value`.
        unsafe { &raw mut (*self.state.get()).fired }
    }

    /// `Reset(timeout)`: reset the timer, so it will fire again after the timeout.
    pub(crate) fn reset(&'static self, timeout: TPeriod) {
        // Unregistration and re-registration is necessary because the period is used as the sort
        // key in base_timer_sorter.
        with_timers(|timers| timers.erase(self.address(), self.period()));
        // SAFETY: The module's contract; one store.
        unsafe { (&raw mut (*self.state.get()).period).write(timeout) };
        with_timers(|timers| register_timer(timers, self.address(), timeout, Timer::Rust(self)));

        // SAFETY: As above.
        unsafe {
            self.fired().write(false);
            self.elapsed().write(Wrapping(0));
        }
    }

    /// `Abort()`: abort the timer so it doesn't fire if it hasn't yet.
    pub(crate) fn abort(&self) {
        // SAFETY: The module's contract; one store.
        unsafe { self.fired().write(true) };
    }

    /// `HasFired()`: check whether the timeout occurred.
    pub(crate) fn has_fired(&self) -> bool {
        // SAFETY: The module's contract; one load.
        unsafe { self.fired().read() }
    }
}

/// One timer of the set.
#[derive(Clone, Copy)]
enum Timer {
    /// A timer C++ declares.
    Native(NativeTimer<TPeriod, Wrapping<TElapsed>>),
    /// A timer Rust declares.
    Rust(&'static TimeoutTimer),
}
impl Timer {
    /// `IntervalTimer<TimerGameTick>::Elapsed` or `TimeoutTimer<TimerGameTick>::Elapsed`: `Err`
    /// when the callback threw, which leaves a timeout not fired.
    #[expect(unsafe_code, reason = "loads and stores the timer's live members")]
    fn elapsed(
        self,
        session: &Session<'_>,
        delta: TElapsed,
        exception: *mut ConsoleException,
    ) -> Outcome {
        let (period, elapsed, fired) = match &self {
            Self::Native(timer) => (timer.period(), timer.elapsed, timer.fired()),
            Self::Rust(timer) => (timer.period(), timer.elapsed(), timer.fired()),
        };
        let callback = |count| match self {
            Self::Native(timer) => complete(timer.callback(count, exception)),
            Self::Rust(timer) => (timer.callback)(session),
        };
        let (delta, value) = (Wrapping(delta), Wrapping(period.value));

        if fired.is_null() {
            if period.value == 0 {
                return Ok(());
            }
            // SAFETY: The module's contract: the storage of a timer in the set.
            let count = unsafe { periods_passed(elapsed, delta, value) };
            if count > 0 {
                callback(count)?;
            }
            return Ok(());
        }

        // SAFETY: The module's contract: the `fired` of a timer in the set, here and below.
        if unsafe { fired.read() } {
            return Ok(());
        }
        if period.value == 0 {
            return Ok(());
        }
        // SAFETY: As for an interval.
        if unsafe { timeout_passed(elapsed, delta, value) } {
            callback(1)?;
            // SAFETY: As above.
            unsafe { fired.write(true) };
        }
        Ok(())
    }
}

/// `TimerManager<TimerGameTick>::GetTimers()`, which [`with_timers`] creates.
static TIMERS: GameState<Option<Timers<TPeriod, Timer>>> = GameState::new(None);

/// Runs `f`, which calls no callback, on the timer set. Its first use creates the set with the
/// timers Rust declares.
#[expect(unsafe_code, reason = "borrows the serialised timer set for the call")]
fn with_timers<R>(f: impl FnOnce(&mut Timers<TPeriod, Timer>) -> R) -> R {
    // SAFETY: The module's contract: the set is serialised, and the borrow ends with `f`.
    let timers = unsafe { &mut *TIMERS.get() }.get_or_insert_with(|| {
        let mut timers = Timers::new();
        for timer in [
            &crate::company::NEW_COMPETITOR_TIMEOUT,
            &crate::newgrf_profiling::PROFILING_FINISH_TIMEOUT,
        ] {
            timers.insert(timer.address(), timer.period(), Timer::Rust(timer));
        }
        timers
    });
    f(timers)
}

/// `TimerManager<TimerGameTick>::RegisterTimer`. `Validate` runs only in an asserting build, as
/// its `#ifdef WITH_ASSERT` does.
fn register_timer(
    timers: &mut Timers<TPeriod, Timer>,
    address: usize,
    period: TPeriod,
    timer: Timer,
) {
    native_assert!(validate(timers, period));
    timers.insert(address, period, timer);
}

/// `TimerManager<TimerGameTick>::Validate`: whether `period` may register.
fn validate(timers: &Timers<TPeriod, Timer>, period: TPeriod) -> bool {
    if period.priority == Priority::NONE {
        return true;
    }

    // Validate we didn't make a developer error and scheduled more than one entry on the same
    // priority. There can only be one timer on a specific priority, to ensure we are
    // deterministic, and to avoid container sort order invariant issues with timer period
    // saveload.
    timers.iter().all(|timer| {
        let registered = match timer {
            Timer::Native(timer) => timer.period(),
            Timer::Rust(timer) => timer.period(),
        };
        registered.priority != period.priority
    })
}

/// `TimerManager<TimerGameTick>::Elapsed`: `Err` when a callback threw, which ends the pass. A
/// timer that a callback registers behind the current one runs in the same pass.
pub(crate) fn elapsed(
    session: &Session<'_>,
    delta: TElapsed,
    exception: *mut ConsoleException,
) -> Outcome {
    set_tick_counter(tick_counter().wrapping_add(1));

    let mut place = None;
    while let Some((next, timer)) = with_timers(|timers| timers.next(place)) {
        place = Some(next);
        timer.elapsed(session, delta, exception)?;
    }

    Ok(())
}

/// The members of a [`WindowTickTimer`], at the address by which it registers.
struct WindowTimer<T: WindowState> {
    /// `period`.
    period: TPeriod,
    /// `storage.elapsed`.
    elapsed: std::cell::Cell<Wrapping<TElapsed>>,
    /// What the set calls: [`WindowTimer::elapsed`] with the address of this record.
    binding: TimerBinding,
    /// The window.
    w: WindowRef,
    /// `callback`.
    callback: fn(&T, WindowRef, u32),
}

impl<T: WindowState> WindowTimer<T> {
    /// `this->callback(count)`, with the state of the window.
    #[expect(unsafe_code, reason = "borrows the timer that registered itself")]
    extern "C" fn elapsed(timer: *const c_void, count: u32, _: *mut ConsoleException) -> u8 {
        // SAFETY: The module's contract: the context of this callback is a live timer of type `T`,
        // which nothing changes.
        let timer = unsafe { &*timer.cast::<Self>() };
        T::with_state(timer.w, |this| (timer.callback)(this, timer.w, count));
        1
    }
}

/// `IntervalTimer<TimerGameTick>` of a Rust window: a timer that fires after every `interval` game
/// ticks while unpaused, until it is dropped, with the state of the window that holds it.
pub struct WindowTickTimer<T: WindowState>(Rc<WindowTimer<T>>);

impl<T: WindowState> std::fmt::Debug for WindowTickTimer<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut f = f.debug_struct("WindowTickTimer");
        f.field("period", &self.0.period).finish_non_exhaustive()
    }
}

impl<T: WindowState> WindowTickTimer<T> {
    /// Create a new interval timer of a window. The callback runs on `TimerGameTick::Elapsed`, as
    /// the original's does.
    #[must_use]
    pub fn new(w: WindowRef, interval: TPeriod, callback: fn(&T, WindowRef, u32)) -> Self {
        let timer = Rc::new(WindowTimer {
            period: interval,
            elapsed: std::cell::Cell::new(Wrapping(0)),
            binding: TimerBinding {
                invoke: WindowTimer::<T>::elapsed,
                fired: std::ptr::null_mut(),
            },
            w,
            callback,
        });
        let address = Rc::as_ptr(&timer);
        let native = NativeTimer::new(
            address.cast(),
            &raw const timer.period,
            timer.elapsed.as_ptr(),
            &raw const timer.binding,
        );
        with_timers(|timers| {
            register_timer(timers, address.addr(), interval, Timer::Native(native));
        });
        Self(timer)
    }
}

impl<T: WindowState> Drop for WindowTickTimer<T> {
    fn drop(&mut self) {
        with_timers(|timers| timers.erase(Rc::as_ptr(&self.0).addr(), self.0.period));
    }
}

/// `TimerManager<TimerGameTick>::RegisterTimer` for a C++ timer.
///
/// # Safety
/// The addresses are the timer's members, which live until it unregisters.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the entry under its C name")]
pub unsafe extern "C" fn openttd_rust_tick_register(
    timer: *const c_void,
    period: *const TPeriod,
    elapsed: *mut TElapsed,
    binding: *const TimerBinding,
) {
    let native = NativeTimer::new(timer, period, elapsed.cast(), binding);
    with_timers(|timers| {
        register_timer(
            timers,
            timer as usize,
            native.period(),
            Timer::Native(native),
        );
    });
}

/// `TimerManager<TimerGameTick>::UnregisterTimer` for a C++ timer.
///
/// # Safety
/// `period` is the registered timer's live period.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the entry under its C name")]
pub unsafe extern "C" fn openttd_rust_tick_unregister(
    timer: *const c_void,
    period: *const TPeriod,
) {
    // SAFETY: This function's contract.
    let period = unsafe { period.read() };
    with_timers(|timers| timers.erase(timer as usize, period));
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDTickPeriod" ["clocks"] => TPeriod { priority, value };
}

/// Representation of an invalid number of ticks.
pub const INVALID_TICKS: Ticks = -1;

/// Ticks per day.
///
/// 1 day is 74 ticks; `TimerGameCalendar::date_fract` used to be `uint16_t` and incremented by
/// 885. On an overflow the new day begun and 65535 / 885 = 74. 1 tick is approximately 27 ms.
/// 1 day is thus about 2 seconds (74 * 27 = 1998) on a machine that can run `OpenTTD` normally.
pub const DAY_TICKS: Ticks = 74;
/// Estimation of how many ticks fit in a single second.
#[allow(
    clippy::cast_possible_wrap,
    reason = "the uint quotient initialises the int32_t constant"
)]
pub const TICKS_PER_SECOND: Ticks = (1000 / MILLISECONDS_PER_TICK) as Ticks;

/// Cycle duration for updating station rating.
pub const STATION_RATING_TICKS: Ticks = 185;
/// Cycle duration for updating station acceptance.
pub const STATION_ACCEPTANCE_TICKS: Ticks = 250;
/// Cycle duration for cleaning dead links.
pub const STATION_LINKGRAPH_TICKS: Ticks = 504;
/// Cycle duration for aging cargo.
pub const CARGO_AGING_TICKS: Ticks = 185;
/// Cycle duration for industry production.
pub const INDUSTRY_PRODUCE_TICKS: Ticks = 256;
/// Cycle duration for towns trying to grow (this originates from the size of the town array in
/// TTD).
pub const TOWN_GROWTH_TICKS: Ticks = 70;
/// Cycle duration for lumber mill's extra action.
pub const INDUSTRY_CUT_TREE_TICKS: Ticks = INDUSTRY_PRODUCE_TICKS * 2;

#[cfg(test)]
mod tests;
