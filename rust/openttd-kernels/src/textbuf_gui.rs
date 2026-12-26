/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `textbuf_gui.h`: the layouts of the on-screen keyboard, which `osk_gui.cpp` reads.
//!
//! C++ reads and writes them in place. The game-state mutex serializes every access, and a view of
//! a string ends before the next assignment.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;

/// `_keyboard_opt`: the characters of the keyboard, without and with caps lock.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_keyboard_opt")]
pub(crate) static KEYBOARD_OPT: GameState<[NativeVec<u8>; 2]> =
    GameState::new([NativeVec::new(), NativeVec::new()]);
