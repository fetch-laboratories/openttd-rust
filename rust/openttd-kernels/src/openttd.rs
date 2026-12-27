/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `openttd.h`: some generic types.

/// `GameMode : uint8_t`: mode which defines the state of the game, retaining every underlying
/// `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameMode(u8);
crate::enum_type::impl_underlying!(GameMode, u8; to_underlying, #[cfg(test)] from_underlying);
impl GameMode {
    /// `GM_MENU`.
    pub const GM_MENU: Self = Self(0);
    /// `GM_NORMAL`.
    pub const GM_NORMAL: Self = Self(1);
    /// `GM_EDITOR`.
    pub const GM_EDITOR: Self = Self(2);
    /// `GM_BOOTSTRAP`.
    pub const GM_BOOTSTRAP: Self = Self(3);
}

/// Mode which defines what mode we're switching to. `SwitchMode : uint8_t`, retaining every
/// underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SwitchMode(u8);
impl SwitchMode {
    /// `SM_NONE`.
    pub const SM_NONE: Self = Self(0);
    /// New Game --> 'Random game'.
    pub const SM_NEWGAME: Self = Self(1);
    /// Restart --> 'Random game' with current settings.
    pub const SM_RESTARTGAME: Self = Self(2);
    /// Reload the savegame / scenario / heightmap you started the game with.
    pub const SM_RELOADGAME: Self = Self(3);
    /// Switch to scenario editor.
    pub const SM_EDITOR: Self = Self(4);
    /// Load game, Play Scenario.
    pub const SM_LOAD_GAME: Self = Self(5);
    /// Switch to game intro menu.
    pub const SM_MENU: Self = Self(6);
    /// Save game.
    pub const SM_SAVE_GAME: Self = Self(7);
    /// Save heightmap.
    pub const SM_SAVE_HEIGHTMAP: Self = Self(8);
    /// Generate random land within scenario editor.
    pub const SM_GENRANDLAND: Self = Self(9);
    /// Load scenario from scenario editor.
    pub const SM_LOAD_SCENARIO: Self = Self(10);
    /// Load a heightmap and start a new game from it.
    pub const SM_START_HEIGHTMAP: Self = Self(11);
    /// Load heightmap from scenario editor.
    pub const SM_LOAD_HEIGHTMAP: Self = Self(12);
    /// Load a heightmap and start a new game from it with current settings.
    pub const SM_RESTART_HEIGHTMAP: Self = Self(13);
    /// Join a network game.
    pub const SM_JOIN_GAME: Self = Self(14);
}

use crate::game_state::GameState;
use crate::services::ByteSpan;

/// `_save_config`: whether a change of a setting is saved to the configuration file. C++ reads and
/// writes it in place, under the game-state mutex.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_save_config")]
pub(crate) static SAVE_CONFIG: GameState<bool> = GameState::new(false);

/// `_save_config`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn save_config() -> bool {
    // SAFETY: The static's contract.
    unsafe { SAVE_CONFIG.get().read() }
}

/// `DisplayOptions : uint8_t`: display options, bit numbers of `_display_opt`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayOptions(u8);
crate::enum_type::impl_underlying!(DisplayOptions, u8; to_underlying);
impl DisplayOptions {
    /// Display town names.
    pub const DO_SHOW_TOWN_NAMES: Self = Self(0);
    /// Display station names.
    pub const DO_SHOW_STATION_NAMES: Self = Self(1);
    /// Display signs.
    pub const DO_SHOW_SIGNS: Self = Self(2);
    /// Perform palette animation.
    pub const DO_FULL_ANIMATION: Self = Self(3);
    /// Also draw details of track and roads.
    pub const DO_FULL_DETAIL: Self = Self(5);
    /// Display waypoint names.
    pub const DO_SHOW_WAYPOINT_NAMES: Self = Self(6);
    /// Display signs, station names and waypoint names of opponent companies. Buoys and
    /// oilrig-stations are always shown, even if this option is turned off.
    pub const DO_SHOW_COMPETITOR_SIGNS: Self = Self(7);
}

/// Modes of pausing we've got. `enum class PauseMode : uint8_t`, retaining every underlying
/// `u8` value, as a command's input may hold any.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PauseMode(u8);
crate::enum_type::impl_underlying!(PauseMode, u8; to_underlying, from_underlying);
impl PauseMode {
    /// A game normally paused
    pub const Normal: Self = Self(0);
    /// A game paused for saving/loading
    pub const SaveLoad: Self = Self(1);
    /// A game paused for '`pause_on_join`'
    pub const Join: Self = Self(2);
    /// A game paused because a (critical) error
    pub const Error: Self = Self(3);
    /// A game paused for '`min_active_clients`'
    pub const ActiveClients: Self = Self(4);
    /// A game paused by a game script
    pub const GameScript: Self = Self(5);
    /// A game paused due to the link graph schedule lagging
    pub const LinkGraph: Self = Self(6);
    /// A game paused, and a command executed during the pause; resets on autosave
    pub const CommandDuringPause: Self = Self(7);
}

/// `PauseModes`, `EnumBitSet<PauseMode, uint8_t>`, retaining every underlying `u8` value. The
/// default is the empty set, `{}`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PauseModes(u8);
crate::strong_typedef_type::impl_base!(PauseModes, u8);
crate::base_bitset_type::impl_enum_bitset!(PauseModes, PauseMode, u8; from_element, test);
impl PauseModes {
    /// `BaseBitSet::Set(Tvalue_type value)`: set the value-th bit.
    pub fn set(&mut self, value: PauseMode) -> &mut Self {
        self.0 = crate::base_bitset_type::set_u8(self.0, value.0);
        self
    }
    /// `BaseBitSet::Reset(Tvalue_type value)`: reset the value-th bit.
    pub fn reset(&mut self, value: PauseMode) -> &mut Self {
        self.0 = crate::base_bitset_type::reset_u8(self.0, value.0);
        self
    }
    /// `BaseBitSet::Any()`: test if any of the bits are set.
    #[must_use]
    pub const fn any(self) -> bool {
        self.0 != 0
    }
    /// `BaseBitSet::None()`: test if none of the bits are set.
    #[must_use]
    pub const fn none(self) -> bool {
        self.0 == 0
    }
}

/// `ShowInfoI`: show some information on the console or, on Windows without one, in a window.
///
/// # Safety
/// `str` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_show_info(str: ByteSpan) {
    // SAFETY: This function's contract.
    crate::os::show_info(unsafe { str.bytes() });
}

/// `ShowOSErrorBox`: show an error message box with the operating system's own means.
///
/// # Safety
/// `buf` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_show_os_error_box(buf: ByteSpan) {
    // SAFETY: This function's contract.
    crate::os::show_os_error_box(unsafe { buf.bytes() });
}

/// `OSOpenBrowser`: open the address in the player's browser.
///
/// # Safety
/// `url` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_os_open_browser(url: ByteSpan) {
    // SAFETY: This function's contract.
    crate::os::os_open_browser(unsafe { url.bytes() });
}
