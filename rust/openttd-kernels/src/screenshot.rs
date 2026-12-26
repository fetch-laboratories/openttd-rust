/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `screenshot.h`: the format of the screenshots.
//!
//! C++ reads and writes it in place. The game-state mutex serializes every access, and a view of
//! a string ends before the next assignment.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;

/// `_screenshot_format_name`: extension of the current screenshot format.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_screenshot_format_name")]
pub(crate) static SCREENSHOT_FORMAT_NAME: GameState<NativeVec<u8>> =
    GameState::new(NativeVec::new());
