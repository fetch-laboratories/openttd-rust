/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Stuff related to the (main) toolbar (`toolbar_gui.h`), whose windows are still C++.

use crate::game_state::GameState;

/// `_toolbar_width`: width of the toolbar, shared by statusbar. The toolbar window stores it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_toolbar_width")]
static TOOLBAR_WIDTH: GameState<u32> = GameState::new(0);

/// `_toolbar_width`.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn toolbar_width() -> u32 {
    // SAFETY: The contract of `game_state.rs`; the load takes no reference.
    unsafe { TOOLBAR_WIDTH.get().read() }
}
