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

use crate::bitmath_func::has_bit;
use crate::game_state::GameState;
use crate::openttd::{DisplayOptions, GameMode};
use crate::session::game_mode;
use crate::station_type::StationFacilities;
use openttd_core::base_bitset_type::{flip_u8, flip_u32, set_u32};

/// `TransparencyOption`: transparency option bits: which position in `_transparency_opt` stands
/// for which transparency.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransparencyOption(u8);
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
    /// `TO_INVALID`: no option.
    pub const TO_INVALID: Self = Self(10);

    /// `1 << to`: the option's bit.
    pub(crate) const fn bit(self) -> TransparencyOptionBits {
        set_u32(0, self.0)
    }
}

/// `TransparencyOptionBits`: transparency option bits
pub(crate) type TransparencyOptionBits = u32;

/// Declare the variables under their C++ names.
macro_rules! globals {
    ($($(#[$doc:meta])* $name:ident ($cpp:literal): $type:ty = $value:expr;)+) => {$(
        $(#[$doc])*
        #[unsafe(export_name = $cpp)]
        #[expect(unsafe_code, reason = "exports the storage under its C++ name")]
        pub(crate) static $name: GameState<$type> = GameState::new($value);
    )+};
}
globals! {
    /// The bits that should be transparent.
    TRANSPARENCY_OPT ("_transparency_opt"): TransparencyOptionBits = 0;
    /// Prevent these bits from flipping with X.
    TRANSPARENCY_LOCK ("_transparency_lock"): TransparencyOptionBits = 0;
    /// The bits that should be invisible.
    INVISIBILITY_OPT ("_invisibility_opt"): TransparencyOptionBits = 0;
    /// What do we want to draw/do?
    DISPLAY_OPT ("_display_opt"): u8 = 0;
    /// What station facilities to draw.
    FACILITY_DISPLAY_OPT ("_facility_display_opt"): StationFacilities = StationFacilities::EMPTY;
}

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

/// `_transparency_opt = options`.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub(crate) fn set_transparency_opt(options: TransparencyOptionBits) {
    // SAFETY: The module's contract; one store.
    unsafe { TRANSPARENCY_OPT.get().write(options) };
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

/// `ToggleTransparency`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_toggle_transparency(to: u8) {
    toggle_transparency(TransparencyOption(to));
}
