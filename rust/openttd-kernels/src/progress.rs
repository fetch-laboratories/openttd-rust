/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to modal progress (`progress.h`).

use crate::game_state::GameState;

/// `_in_modal_progress`: are we in a modal progress or not? `SetModalProgress` stores it, which is
/// still C++.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_in_modal_progress")]
static IN_MODAL_PROGRESS: GameState<bool> = GameState::new(false);

/// `HasModalProgress`: check if we are currently in a modal progress state.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn has_modal_progress() -> bool {
    // SAFETY: The contract of `game_state.rs`; the load takes no reference.
    unsafe { IN_MODAL_PROGRESS.get().read() }
}

/// `SetModalProgress` for a test.
#[cfg(test)]
#[expect(unsafe_code, reason = "one store of the module's static")]
pub(crate) fn set_modal_progress(state: bool) {
    // SAFETY: As for the load.
    unsafe { IN_MODAL_PROGRESS.get().write(state) }
}
