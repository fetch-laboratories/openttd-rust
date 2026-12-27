/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The script file console commands and the scheduled script (`console_cmds.cpp`).
//!
//! The statics are game state: the game-state mutex or startup serializes them, and each access
//! is one load or store, or a copy that ends before a command runs. A command that throws ends
//! the script it is in, and leaves the depth where it is, as an unwinding `ConExec` does.

use super::help;
use crate::console::{ICON_CMDLN_SIZE, Threw};
use crate::console_func::{iconsole_cmd_exec, iconsole_print};
use crate::console_type::{CC_DEFAULT, CC_ERROR, CC_INFO};
use crate::debug::{Bytes, format};
use crate::fileio_func::{fio_check_file_exists, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::services_assert::native_assert;
use crate::stdio;
use crate::timer_game_common::{ConsoleException, IntervalTimer, Priority, TPeriod, Trigger};
use std::ffi::c_void;

/// `_script_current_depth`: depth of scripts running (used to abort execution when `ConReturn` is
/// encountered).
static SCRIPT_CURRENT_DEPTH: GameState<u32> = GameState::new(0);

/// `_script_current_depth`.
#[expect(unsafe_code, reason = "a load of the serialized static")]
pub(super) fn script_current_depth() -> u32 {
    // SAFETY: The module's contract.
    unsafe { SCRIPT_CURRENT_DEPTH.get().read() }
}

/// `_script_current_depth = depth`.
#[expect(unsafe_code, reason = "a store to the serialized static")]
fn set_script_current_depth(depth: u32) {
    // SAFETY: The module's contract.
    unsafe { SCRIPT_CURRENT_DEPTH.get().write(depth) };
}

/// `_scheduled_monthly_script`: script scheduled to execute by the `schedule` console command
/// (empty if no script is scheduled).
static SCHEDULED_MONTHLY_SCRIPT: GameState<Vec<u8>> = GameState::new(Vec::new());

/// `_scheduled_monthly_script`, a copy.
#[expect(unsafe_code, reason = "a copy of the serialized static")]
fn scheduled_monthly_script() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { (*SCHEDULED_MONTHLY_SCRIPT.get()).clone() }
}

/// `_scheduled_monthly_script = filename`.
#[expect(unsafe_code, reason = "a store to the serialized static")]
fn set_scheduled_monthly_script(filename: Vec<u8>) {
    // SAFETY: The module's contract.
    unsafe { *SCHEDULED_MONTHLY_SCRIPT.get() = filename };
}

/// Timer that runs every month of game time for the `schedule` console command.
pub(super) static SCHEDULED_MONTHLY_TIMER: IntervalTimer = IntervalTimer::new(
    TPeriod {
        trigger: Trigger::MONTH,
        priority: Priority::NONE,
    },
    run_scheduled_monthly_console,
);

/// The callback of [`SCHEDULED_MONTHLY_TIMER`]: 0 when the script threw.
extern "C" fn run_scheduled_monthly_console(
    _: *const c_void,
    exception: *mut ConsoleException,
) -> u8 {
    let filename = scheduled_monthly_script();
    if filename.is_empty() {
        return 1;
    }

    /* Clear the schedule before rather than after the script to allow the script to itself call
     * schedule without it getting immediately cleared. */
    set_scheduled_monthly_script(Vec::new());

    iconsole_print!(
        CC_DEFAULT,
        "Executing scheduled script file '{}'...",
        Bytes(&filename)
    );
    let command = format(format_args!("exec {}", Bytes(&filename)));
    u8::from(iconsole_cmd_exec(&command, 0, exception).is_ok())
}

/// `ConExec`.
pub(super) fn con_exec(argv: &[&[u8]], exception: *mut ConsoleException) -> Result<bool, Threw> {
    if argv.is_empty() {
        return Ok(help(&[
            "Execute a local script file. Usage: 'exec <script> [0]'.",
            "By passing '0' after the script name, no warning about a missing script file will be shown.",
        ]));
    }

    let &[_, filename, ref rest @ ..] = argv else {
        return Ok(false);
    };

    let Some(script_file) = fio_fopen_file(filename, b"r", Subdirectory::BASE_DIR, None) else {
        if rest.first() != Some(&&b"0"[..]) {
            iconsole_print!(CC_ERROR, "Script file '{}' not found.", Bytes(filename));
        }
        return Ok(true);
    };

    if script_current_depth() == 11 {
        iconsole_print(CC_ERROR, b"Maximum 'exec' depth reached; script A is calling script B is calling script C ... more than 10 times.");
        return Ok(true);
    }

    set_script_current_depth(script_current_depth().wrapping_add(1));
    let script_depth = script_current_depth();

    let mut buffer = [0; ICON_CMDLN_SIZE as usize];
    while let Some(mut cmdline) = stdio::read_line(script_file.as_ptr(), &mut buffer) {
        /* Remove newline characters from the executing script */
        let last_non_newline = cmdline.iter().rposition(|c| !b"\r\n".contains(c));
        if let Some(last_non_newline) = last_non_newline {
            cmdline = &cmdline[..=last_non_newline];
        }

        iconsole_cmd_exec(cmdline, 0, exception)?;
        /* Ensure that we are still on the same depth or that we returned via 'return'. */
        native_assert!(
            script_current_depth() == script_depth
                || script_current_depth() == script_depth.wrapping_sub(1)
        );

        /* The 'return' command was executed. */
        if script_current_depth() == script_depth.wrapping_sub(1) {
            break;
        }
    }

    if stdio::file_error(script_file.as_ptr()) {
        iconsole_print!(
            CC_ERROR,
            "Encountered error while trying to read from script file '{}'.",
            Bytes(filename)
        );
    }

    if script_current_depth() == script_depth {
        set_script_current_depth(script_depth.wrapping_sub(1));
    }
    Ok(true)
}

/// `ConSchedule`.
pub(super) fn con_schedule(argv: &[&[u8]]) -> bool {
    let &[_, b"on-next-calendar-month", filename, ..] = argv else {
        return help(&[
            "Schedule a local script to execute later. Usage: 'schedule on-next-calendar-month <script>'.",
        ]);
    };

    /* Check if the file exists. It might still go away later, but helpful to show an error now. */
    if !fio_check_file_exists(filename, Subdirectory::BASE_DIR) {
        iconsole_print!(CC_ERROR, "Script file '{}' not found.", Bytes(filename));
        return true;
    }

    /* We only support a single script scheduled, so we tell the user what's happening if there was already one. */
    let scheduled = scheduled_monthly_script();
    if scheduled.is_empty() {
        iconsole_print!(
            CC_INFO,
            "Script file '{}' scheduled to execute at the start of next calendar month.",
            Bytes(filename)
        );
    } else if filename == scheduled {
        iconsole_print!(
            CC_INFO,
            "Script file '{}' was already scheduled to execute at the start of next calendar month.",
            Bytes(filename)
        );
    } else {
        iconsole_print!(
            CC_INFO,
            "Script file '{}' scheduled to execute at the start of next calendar month, replacing the previously scheduled script file '{}'.",
            Bytes(filename),
            Bytes(&scheduled)
        );
    }

    /* Store the filename to be used by _schedule_timer on the start of next calendar month. */
    set_scheduled_monthly_script(filename.to_vec());

    true
}

/// `ConReturn`.
pub(super) fn con_return(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Stop executing a running script. Usage: 'return'."]);
    }

    set_script_current_depth(script_current_depth().wrapping_sub(1));
    true
}
