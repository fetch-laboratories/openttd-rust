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

#[cfg(test)]
mod tests {
    use super::{change_autosave_frequency, register};
    use crate::fileio_func::fixture::TestSearchPaths;
    use crate::openttd::{PauseMode, PauseModes};
    use crate::saveload::control::do_autosave;
    use crate::session::{pause_mode, set_pause_mode};
    use crate::settings_type::settings_client;
    use crate::test_kit::TestDir;
    use crate::timer_game_realtime::elapsed;
    use crate::window_func::testing::{Effect, observe};
    use std::cell::RefCell;

    thread_local! {
        /// `_do_autosave` at each time that something was set dirty.
        static STATES: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    }

    /// No scenario runs for the minute that the shortest interval takes. The timer is off until the
    /// settings give it an interval. It then runs in a pause that a command interrupted, which it
    /// ends, and shows on the status bar for as long as it saves.
    #[test]
    fn the_autosave_ends_the_pause_of_a_command_and_shows_that_it_saves() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let dir = TestDir::new();
        let _paths = TestSearchPaths::new(&[&dir]);
        crate::saveload::control::testing::start_save();
        crate::debug::tests::take();
        crate::debug::set_debug_string(b"sl=2", |_| unreachable!("a level"));
        crate::window_func::testing::bind();
        observe(Some(|effect| {
            if matches!(effect, Effect::SetWindowDirty(..)) {
                STATES.with_borrow_mut(|states| states.push(do_autosave()));
            }
        }));
        let mut paused = PauseModes::from_element(PauseMode::Normal);
        paused.set(PauseMode::CommandDuringPause);
        set_pause_mode(paused);

        register();
        assert!(elapsed(600_000, std::ptr::null_mut()));
        assert_eq!(STATES.take(), [], "no interval yet");

        settings_client().gui.max_num_autosaves.set(16);
        settings_client().gui.autosave_interval.set(1);
        change_autosave_frequency(true);
        assert!(elapsed(59_999, std::ptr::null_mut()));
        assert_eq!(STATES.take(), [], "less than a minute");
        assert!(elapsed(1, std::ptr::null_mut()));
        assert_eq!(STATES.take(), [true, false]);
        assert_eq!(pause_mode(), PauseModes::from_element(PauseMode::Normal));

        // The pause that is left stops the timer.
        assert!(elapsed(60_000, std::ptr::null_mut()));
        assert_eq!(STATES.take(), []);

        // The next save has the next number.
        set_pause_mode(PauseModes::default());
        assert!(elapsed(60_000, std::ptr::null_mut()));
        assert_eq!(STATES.take(), [true, false]);
        let names: Vec<_> = crate::debug::tests::take()
            .into_iter()
            .map(|(_, _, line)| String::from_utf8(line).unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "Autosaving to 'autosave0.sav'",
                "Autosaving to 'autosave1.sav'"
            ]
        );
    }
}
