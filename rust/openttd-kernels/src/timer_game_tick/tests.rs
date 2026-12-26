/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The timer set and `Elapsed` of the tick clock, against the statements of
//! `timer/timer_game_tick.cpp` and `timer/timer_manager.h`.

use super::*;
use crate::company::NEW_COMPETITOR_TIMEOUT;
use crate::timer_manager::testing::{TestTimer, on_callback, take};
use std::cell::Cell;

type Native = TestTimer<TPeriod, TElapsed>;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The timer a callback registers.
    static ADDED: Cell<*mut Native> = const { Cell::new(std::ptr::null_mut()) };
}

const fn none(value: u32) -> TPeriod {
    TPeriod::new(Priority::NONE, value)
}

/// `RegisterTimer(timer)`.
#[expect(unsafe_code, reason = "registers a timer the test leaked")]
fn register(timer: *mut Native) {
    // SAFETY: The leaked timer lives for the test's process.
    unsafe {
        openttd_rust_tick_register(
            timer.cast(),
            &raw const (*timer).period,
            &raw mut (*timer).elapsed,
            &raw const (*timer).head.binding,
        );
    }
}

/// `TimerManager<TimerGameTick>::Elapsed(delta)`.
fn elapse(delta: TElapsed) -> Outcome {
    let session = Session::new(&crate::test_tables::SESSION, std::ptr::null_mut());
    elapsed(&session, delta, std::ptr::null_mut())
}

fn leak(timers: Vec<Native>) -> &'static mut [Native] {
    Box::leak(timers.into_boxed_slice())
}

/// Timers run by period, and those of one period by address, whatever the order of their
/// registration. A timer that a callback registers behind the current one runs in the same pass.
#[test]
fn timers_run_in_order_over_the_live_set() {
    let timers = leak(vec![
        Native::interval('a', none(2)),
        Native::interval('b', none(2)),
        Native::interval('c', none(1)),
        Native::interval('d', none(3)),
        Native::interval('e', none(1)),
    ]);
    ADDED.set(&raw mut timers[3]);
    for index in [1, 0, 4, 2] {
        register(&raw mut timers[index]);
    }
    on_callback(Some(|name| {
        if name == 'a' && !ADDED.get().is_null() {
            register(ADDED.replace(std::ptr::null_mut()));
        }
        1
    }));

    set_tick_counter(TickCounter::MAX);
    assert_eq!(elapse(6), Ok(()));
    assert_eq!(tick_counter(), 0);
    let runs = [('c', 6), ('e', 6), ('a', 3), ('b', 3), ('d', 2)];
    assert_eq!(take(), runs.map(|(name, count)| (name, count, None)));
}

/// An interval passes the count of whole periods in one call and keeps the remainder; a zero
/// period adds nothing. A timeout is fired only after its callback, runs once, and stays not
/// fired when the callback throws, which also ends the pass.
#[test]
fn elapsed_time_adds_up() {
    let timers = leak(vec![
        Native::interval('z', none(0)),
        Native::interval('i', none(4)),
        Native::interval('t', none(5)),
        Native::interval('u', none(6)),
        Native::interval('l', none(7)),
    ]);
    timers[2].start_timeout();
    timers[3].start_timeout();
    for timer in timers.iter_mut() {
        register(timer);
    }

    assert_eq!(elapse(3), Ok(()));
    assert_eq!(take(), []);
    on_callback(Some(|name| u8::from(name != 'u')));
    assert_eq!(elapse(8), Err(()));
    assert_eq!(
        take(),
        [('i', 2, None), ('t', 1, Some(false)), ('u', 1, Some(false))]
    );
    let state = |timer: &Native| (timer.elapsed, timer.fired);
    let states: Vec<_> = timers.iter().map(state).collect();
    assert_eq!(
        states,
        [(0, false), (3, false), (11, true), (11, false), (3, false)]
    );

    // The timeout that threw is still due; the one that fired stays as it is.
    on_callback(None);
    assert_eq!(elapse(0), Ok(()));
    assert_eq!(take(), [('u', 1, Some(false))]);
    assert_eq!(
        (state(&timers[2]), state(&timers[3])),
        ((11, true), (11, true))
    );
}

/// A load writes the competitor timeout's period in place. The next `Reset` still finds the
/// timer: the set keeps one entry of it, beside the profiler's.
#[test]
#[expect(unsafe_code, reason = "writes the timeout's members as a load does")]
fn a_loaded_competitor_timeout_resets_to_one_entry() {
    let timeout = &NEW_COMPETITOR_TIMEOUT;
    assert!(timeout.has_fired());
    // SAFETY: The process's one test reaches the timeout.
    unsafe {
        timeout.period_value().write(24_284);
        timeout.elapsed().write(Wrapping(24_000));
        timeout.fired().write(false);
    }
    timeout.reset(TPeriod::new(Priority::COMPETITOR_TIMEOUT, 7));
    let places = with_timers(|timers| {
        let periods = timers.iter().map(|timer| match timer {
            Timer::Native(_) => unreachable!("the test registers no C++ timer"),
            Timer::Rust(timer) => timer.period(),
        });
        periods.collect::<Vec<_>>()
    });
    assert_eq!(
        places,
        [none(0), TPeriod::new(Priority::COMPETITOR_TIMEOUT, 7)]
    );
    // SAFETY: As above.
    assert_eq!(unsafe { timeout.elapsed().read() }, Wrapping(0));
    assert!(!timeout.has_fired());
}
