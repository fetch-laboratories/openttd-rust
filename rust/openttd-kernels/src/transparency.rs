/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to transparency (`transparency.h`), and the display options.
//!
//! Contract: as [`crate::gfx_func`]'s. The windows and the settings read and write the variables
//! in place, under the game-state mutex or at startup.

use crate::bitmath_func::{gb, has_bit};
use crate::game_state::GameState;
use crate::gfx_func::screen::mark_whole_screen_dirty;
use crate::openttd::{DisplayOptions, GameMode};
use crate::session::game_mode;
use crate::station_type::StationFacilities;
use openttd_core::base_bitset_type::{flip_u8, flip_u32, set_u32};

/// `TransparencyOption`: transparency option bits: which position in `_transparency_opt` stands
/// for which transparency.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransparencyOption(u8);
crate::enum_type::impl_underlying!(TransparencyOption, u8; from_underlying);
impl TransparencyOption {
    /// signs
    pub const TO_SIGNS: Self = Self(0);
    /// trees
    pub const TO_TREES: Self = Self(1);
    /// town buildings
    pub const TO_HOUSES: Self = Self(2);
    /// industries
    pub const TO_INDUSTRIES: Self = Self(3);
    /// company buildings - depots, stations, HQ, ...
    pub const TO_BUILDINGS: Self = Self(4);
    /// bridges
    pub const TO_BRIDGES: Self = Self(5);
    /// other objects such as transmitters and lighthouses
    pub const TO_STRUCTURES: Self = Self(6);
    /// catenary
    pub const TO_CATENARY: Self = Self(7);
    /// loading and cost/income text
    pub const TO_TEXT: Self = Self(8);
    /// The end of the options.
    const TO_END: Self = Self(9);
    /// `TO_INVALID`: no option.
    pub const TO_INVALID: Self = Self(10);

    /// `1 << to`: the option's bit.
    pub(crate) const fn bit(self) -> TransparencyOptionBits {
        set_u32(0, self.0)
    }
}

/// `TransparencyOptionBits`: transparency option bits
pub(crate) type TransparencyOptionBits = u32;

/// `_transparency_opt`: the bits that should be transparent.
pub(crate) static TRANSPARENCY_OPT: GameState<TransparencyOptionBits> = GameState::new(0);
/// `_invisibility_opt`: the bits that should be invisible.
pub(crate) static INVISIBILITY_OPT: GameState<TransparencyOptionBits> = GameState::new(0);
/// `_display_opt`: what do we want to draw/do?
pub(crate) static DISPLAY_OPT: GameState<u8> = GameState::new(0);
/// `_facility_display_opt`: what station facilities to draw.
pub(crate) static FACILITY_DISPLAY_OPT: GameState<StationFacilities> =
    GameState::new(StationFacilities::EMPTY);
/// `_transparency_lock`: prevent these bits from flipping with X.
pub(crate) static TRANSPARENCY_LOCK: GameState<TransparencyOptionBits> = GameState::new(0);

/// One load of a variable of this module.
#[expect(unsafe_code, reason = "loads the module's static")]
fn load<T: Copy>(variable: &GameState<T>) -> T {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { variable.get().read() }
}

/// `_transparency_opt`.
pub(crate) fn transparency_opt() -> TransparencyOptionBits {
    load(&TRANSPARENCY_OPT)
}

/// One store to a variable of this module.
#[expect(unsafe_code, reason = "stores the module's static")]
fn store<T>(variable: &GameState<T>, value: T) {
    // SAFETY: The module's contract; one store.
    unsafe { variable.get().write(value) };
}

/// `_transparency_opt = options`.
pub(crate) fn set_transparency_opt(options: TransparencyOptionBits) {
    store(&TRANSPARENCY_OPT, options);
}

/// `HasBit(_transparency_lock, option)`.
#[must_use]
pub fn is_transparency_locked(to: TransparencyOption) -> bool {
    has_bit(load(&TRANSPARENCY_LOCK), to.0)
}

/// `HasBit(_invisibility_opt, option)`, whether or not the option is transparent.
#[must_use]
pub fn has_invisibility_bit(to: TransparencyOption) -> bool {
    has_bit(load(&INVISIBILITY_OPT), to.0)
}

/// `ToggleTransparency`: toggle the transparency option bit.
pub fn toggle_transparency(to: TransparencyOption) {
    set_transparency_opt(flip_u32(transparency_opt(), to.0));
}

/// `IsTransparencySet`: check if the transparency option bit is set and if we aren't in the game
/// menu (there's never transparency).
#[must_use]
pub fn is_transparency_set(to: TransparencyOption) -> bool {
    has_bit(load(&TRANSPARENCY_OPT), to.0) && game_mode() != GameMode::GM_MENU
}

/// `IsInvisibilitySet`: check if the invisibility option bit is set and if we aren't in the game
/// menu (there's never transparency).
pub(crate) fn is_invisibility_set(to: TransparencyOption) -> bool {
    has_bit(load(&TRANSPARENCY_OPT) & load(&INVISIBILITY_OPT), to.0)
        && game_mode() != GameMode::GM_MENU
}

/// `ToggleInvisibility`: toggle the invisibility option bit.
pub fn toggle_invisibility(to: TransparencyOption) {
    store(&INVISIBILITY_OPT, flip_u32(load(&INVISIBILITY_OPT), to.0));
}

/// `ToggleInvisibilityWithTransparency`: toggles between invisible and solid state. If object is
/// transparent, then it is made invisible. Used by the keyboard shortcuts.
pub fn toggle_invisibility_with_transparency(to: TransparencyOption) {
    if is_invisibility_set(to) {
        store(&INVISIBILITY_OPT, load(&INVISIBILITY_OPT) & !to.bit());
        set_transparency_opt(transparency_opt() & !to.bit());
    } else {
        store(&INVISIBILITY_OPT, load(&INVISIBILITY_OPT) | to.bit());
        set_transparency_opt(transparency_opt() | to.bit());
    }
}

/// `ToggleTransparencyLock`: toggle the transparency lock bit.
pub fn toggle_transparency_lock(to: TransparencyOption) {
    store(&TRANSPARENCY_LOCK, flip_u32(load(&TRANSPARENCY_LOCK), to.0));
}

/// `ResetRestoreAllTransparency`: set or clear all non-locked transparency options.
pub fn reset_restore_all_transparency() {
    let lock = load(&TRANSPARENCY_LOCK);
    // if none of the non-locked options are set
    if transparency_opt() & !lock == 0 {
        // set all non-locked options
        set_transparency_opt(transparency_opt() | gb(!lock, 0, TransparencyOption::TO_END.0));
    } else {
        // clear all non-locked options
        set_transparency_opt(transparency_opt() & lock);
    }

    mark_whole_screen_dirty();
}

/// `_facility_display_opt`.
#[must_use]
pub fn facility_display_opt() -> StationFacilities {
    load(&FACILITY_DISPLAY_OPT)
}

/// `_display_opt`.
#[must_use]
pub fn display_opt() -> u8 {
    load(&DISPLAY_OPT)
}

/// Store `_display_opt`.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub fn set_display_opt(value: u8) {
    // SAFETY: The module's contract; one store.
    unsafe { DISPLAY_OPT.get().write(value) };
}

/// `ToggleBit(_display_opt, option)`.
pub fn toggle_display_opt(option: DisplayOptions) {
    set_display_opt(flip_u8(display_opt(), option.to_underlying()));
}

/// `HasBit(_display_opt, option)`.
#[must_use]
pub fn is_displayed(option: DisplayOptions) -> bool {
    has_bit(display_opt(), option.to_underlying())
}

/// Store `_facility_display_opt`.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub fn set_facility_display_opt(value: StationFacilities) {
    // SAFETY: The module's contract; one store.
    unsafe { FACILITY_DISPLAY_OPT.get().write(value) };
}
