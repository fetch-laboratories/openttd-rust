/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The timer of the regular autosaves (`_autosave_interval` of `openttd.cpp`).

use crate::fios::FiosNumberedSaveName;
use crate::game_state::GameState;
use crate::openttd::PauseMode;
use crate::saveload::control::{do_auto_or_netsave, set_do_autosave};
use crate::session::{pause_mode, set_pause_mode};
use crate::settings_type::settings_client;
use crate::timer_game_common::ConsoleException;
use crate::timer_game_realtime::{IntervalTimer, PeriodFlags, TElapsed, TPeriod};
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;

/// The milliseconds of a minute.
const MINUTE: TElapsed = 60 * 1000;

/// `_autosave_interval`: interval for regular autosaves. Initialized at zero to disable till
/// settings are loaded.
static AUTOSAVE_INTERVAL: IntervalTimer = IntervalTimer::new(
    TPeriod {
        period: 0,
        flag: PeriodFlags::AUTOSAVE,
    },
    autosave,
);

/// Set the status bar dirty, which shows whether an autosave runs.
fn set_status_bar_dirty() {
    crate::window_func::set_window_dirty(WindowClass::WC_STATUS_BAR, WindowNumber::from_base(0));
}

/// The callback of `_autosave_interval`.
#[expect(unsafe_code, reason = "the serialized counter")]
extern "C" fn autosave(_: *const c_void, _: u32, _: *mut ConsoleException) -> u8 {
    /// `_autosave_ctr`.
    static AUTOSAVE_CTR: GameState<Option<FiosNumberedSaveName>> = GameState::new(None);

    /* We reset the command-during-pause mode here, so we don't continue
     * to make auto-saves when nothing more is changing. */
    let mut paused = pause_mode();
    paused.reset(PauseMode::CommandDuringPause);
    set_pause_mode(paused);

    set_do_autosave(true);
    set_status_bar_dirty();

    // SAFETY: The game-state mutex serializes the timers' callbacks, and no save reaches the
    // counter by another way.
    let counter = unsafe { &mut *AUTOSAVE_CTR.get() };
    do_auto_or_netsave(counter.get_or_insert_with(|| FiosNumberedSaveName::new(b"autosave")));

    set_do_autosave(false);
    set_status_bar_dirty();
    1
}

/// Register the timer, as its constructor does in the original.
pub(super) fn register() {
    AUTOSAVE_INTERVAL.register();
}

/// `ChangeAutosaveFrequency`: reset the interval of the autosave.
///
/// If `reset` is not set, this does not set the elapsed time on the timer, so if the interval is
/// smaller, it might result in an autosave being done immediately. `reset` is whether to reset the
/// timer back to zero, or to continue.
pub(crate) fn change_autosave_frequency(reset: bool) {
    let interval = TPeriod {
        period: TElapsed::from(settings_client().gui.autosave_interval.get()) * MINUTE,
        flag: PeriodFlags::AUTOSAVE,
    };
    AUTOSAVE_INTERVAL.set_interval(interval, reset);
}
/// [`change_autosave_frequency`] for `ChangeAutosaveFrequency`.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
extern "C" fn openttd_rust_change_autosave_frequency(reset: bool) {
    change_autosave_frequency(reset);
}
