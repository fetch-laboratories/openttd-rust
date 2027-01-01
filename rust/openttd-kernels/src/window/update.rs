/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `UpdateWindows` (`window.cpp`): what happens to the windows in each frame, and the timers of the
//! window system itself.
//!
//! The safety contract is that of `window_gui.rs`.

use super::input::{decrease_window_counters, handle_autoscroll, handle_key_scrolling};
use super::list::windows_from_back;
use super::process_scheduled_events;
use crate::company_func::refresh_company_windows;
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement, PerformanceMeasurer};
use crate::game_state::GameState;
use crate::gfx_func::cursor::{cursor_tick, draw_mouse_cursor};
use crate::gfx_func::screen::draw_dirty_blocks;
use crate::gfx_type::MILLISECONDS_PER_TICK;
use crate::network::network_dedicated;
use crate::network_chat_gui::{expire_chat_messages, network_draw_chat_message};
use crate::newgrf_debug::end_sprite_picking;
use crate::texteff::move_all_text_effects;
use crate::timer_window::{CoreTimer, TIMER_BLINK_INTERVAL, elapsed};
use crate::viewport::movement::update_viewport_position;
use crate::window_func::invalidate_window_data;
use crate::window_gui::{
    WindowFlag, services, set_window_highlight_colour, window_highlight_colour,
};
use crate::window_type::{WindowClass, WindowNumber};
use std::mem::MaybeUninit;
use std::time::Instant;

/// `_caret_timer`: the clock of the blinking caret.
static CARET_TIMER: GameState<i32> = GameState::new(0);

/// `_realtime_tick_start`: when the windows were last told of the real time; none before that.
static REALTIME_TICK_START: GameState<Option<Instant>> = GameState::new(None);

/// `last_time` of `UpdateWindows`: when it last did something; none before its first call.
static LAST_TIME: GameState<Option<Instant>> = GameState::new(None);

/// The timers of the window system. The original's set sorts timers of one period by address:
/// those of its own static timers rise in this order.
pub(crate) static CORE_TIMERS: [CoreTimer; 6] = [
    // `invalidate_company_windows_interval`, the only one with its period.
    CoreTimer::new(1, |_| refresh_company_windows()),
    // `move_all_text_effects_interval`: slowly move text effects upwards.
    CoreTimer::new(30, move_all_text_effects),
    // `white_border_interval`: blink all windows marked with a white border.
    CoreTimer::new(30, |_| age_white_borders()),
    // `highlight_interval`: blink the window highlight colour constantly.
    CoreTimer::new(TIMER_BLINK_INTERVAL, |_| {
        set_window_highlight_colour(!window_highlight_colour());
    }),
    // `window_interval`: update various of window-related information on a regular interval.
    CoreTimer::new(30, |_| {
        advance_caret_timer();
        cursor_tick();

        handle_key_scrolling();
        handle_autoscroll();
        decrease_window_counters();
    }),
    // `network_message_expired_interval`: check if a chat message is expired on a regular interval.
    CoreTimer::new(1000, |_| expire_chat_messages()),
];

/// `_caret_timer`.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn caret_timer() -> i32 {
    // SAFETY: The module's contract.
    unsafe { CARET_TIMER.get().read() }
}

/// `_caret_timer += 3`.
#[expect(unsafe_code, reason = "a load and a store of the module's static")]
fn advance_caret_timer() {
    let timer = CARET_TIMER.get();
    // SAFETY: The module's contract.
    unsafe { timer.write(timer.read().wrapping_add(3)) };
}

/// The callback of `white_border_interval`.
fn age_white_borders() {
    if network_dedicated() {
        return;
    }

    for w in windows_from_back() {
        if !w.flags().test(WindowFlag::WhiteBorder) {
            continue;
        }
        let white_border_timer = w.white_border_timer().wrapping_sub(1);
        w.set_white_border_timer(white_border_timer);
        if white_border_timer == 0 {
            w.set_flags(w.flags().reset(WindowFlag::WhiteBorder));
            w.set_dirty();
        }
    }
}

/// `CanContinueRealtimeTick`: whether a window may go on with a long piece of work in this frame.
#[expect(unsafe_code, reason = "one load of the module's static")]
#[must_use]
pub fn can_continue_realtime_tick() -> bool {
    // SAFETY: The module's contract.
    let start = unsafe { REALTIME_TICK_START.get().read() };
    start.is_some_and(|start| {
        start.elapsed().as_millis() < u128::from(MILLISECONDS_PER_TICK * 3 / 4)
    })
}

/// `CallWindowRealtimeTickEvent`: dispatch `OnRealtimeTick` event over all windows.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn call_window_realtime_tick_event(delta_ms: u32) {
    // SAFETY: The module's contract.
    unsafe { REALTIME_TICK_START.get().write(Some(Instant::now())) };
    for w in windows_from_back() {
        w.on_realtime_tick(delta_ms);
    }
}

/// The milliseconds since the last call that returned more than 0. The first call returns 0.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    reason = "a load and stores of the module's static; the original's count is an int64_t"
)]
fn milliseconds_passed() -> i64 {
    // SAFETY: The module's contract; the borrow ends with the statement.
    let last_time = *unsafe { &mut *LAST_TIME.get() }.get_or_insert_with(Instant::now);
    let now = Instant::now();
    let delta_ms = now.duration_since(last_time).as_millis() as i64;
    if delta_ms != 0 {
        // SAFETY: The module's contract.
        unsafe { LAST_TIME.get().write(Some(now)) };
    }
    delta_ms
}

/// `UpdateWindows`: update the continuously changing contents of the windows, such as the
/// viewports.
#[expect(
    unsafe_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the contract of the measurements; the original passes the count on as a uint"
)]
#[inline(never)] // Callgrind names it.
pub(crate) fn update_windows() {
    let delta_ms = milliseconds_passed();
    if delta_ms == 0 {
        return;
    }

    let mut storage = MaybeUninit::uninit();
    // SAFETY: The thread of the original's statement, with the game-state mutex.
    let framerate =
        unsafe { PerformanceMeasurer::new(&mut storage, PerformanceElement::PFE_DRAWING) };
    // SAFETY: As above.
    unsafe { PerformanceAccumulator::reset(PerformanceElement::PFE_DRAWWORLD) };

    (services().process_pending_performance_measurements)();

    elapsed(delta_ms);
    call_window_realtime_tick_event(delta_ms as u32);

    // Process invalidations before anything else.
    process_scheduled_events();

    // Skip the actual drawing on dedicated servers without screen. But still empty the
    // invalidation queues above.
    if !network_dedicated() {
        draw_windows(delta_ms as u32);
    }
    drop(framerate);
}

/// The rest of `UpdateWindows`, on a screen.
fn draw_windows(delta_ms: u32) {
    draw_dirty_blocks();

    for w in windows_from_back() {
        // Update viewport only if window is not shaded.
        if w.viewport().is_some() && !w.is_shaded() {
            update_viewport_position(w, delta_ms);
        }
    }
    network_draw_chat_message();
    // Redraw mouse cursor in case it was hidden
    draw_mouse_cursor();

    // We are done with the last draw-frame, so we know what sprites we clicked on. Reset the
    // picker mode and invalidate the window.
    if end_sprite_picking() {
        invalidate_window_data(
            WindowClass::WC_SPRITE_ALIGNER,
            WindowNumber::from_base(0),
            1,
            false,
        );
    }
}
