/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `transparency.h`: what the player hides, and the display options.
//!
//! C++ reads and writes them in place. The game-state mutex serializes every access.

use crate::game_state::GameState;
use crate::station_type::StationFacilities;

/// `_transparency_opt`: the bits that should be transparent.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_transparency_opt")]
pub(crate) static TRANSPARENCY_OPT: GameState<u32> = GameState::new(0);
/// `_transparency_lock`: prevent these bits from flipping with X.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_transparency_lock")]
pub(crate) static TRANSPARENCY_LOCK: GameState<u32> = GameState::new(0);
/// `_invisibility_opt`: the bits that should be invisible.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_invisibility_opt")]
pub(crate) static INVISIBILITY_OPT: GameState<u32> = GameState::new(0);
/// `_display_opt`: what do we want to draw/do?
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_display_opt")]
pub(crate) static DISPLAY_OPT: GameState<u8> = GameState::new(0);
/// `_facility_display_opt`: what station facilities to draw.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_facility_display_opt")]
pub(crate) static FACILITY_DISPLAY_OPT: GameState<StationFacilities> =
    GameState::new(StationFacilities::from_base(0));

/// `_display_opt`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn display_opt() -> u8 {
    // SAFETY: The module's contract.
    unsafe { DISPLAY_OPT.get().read() }
}

/// `_display_opt = value`; one field-sized store.
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_display_opt(value: u8) {
    // SAFETY: The module's contract.
    unsafe { DISPLAY_OPT.get().write(value) };
}
