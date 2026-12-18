/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `game_config.cpp`: the configuration of the Game Script, and the slots that own it.
//!
//! The slots are the original's `_settings_newgame.script_config.game` and
//! `_settings_game.script_config.game`. The records and their contract are
//! `script_config`'s; every entry runs under the game-state mutex or at startup.

use crate::game_state::GameState;
use crate::openttd::GameMode;
use crate::script_config::{
    ScriptConfig, ScriptConfigReset, ScriptSettingSource, Slot, reset_slot,
};
use crate::script_info::{ScriptInfo, ScriptInfoKind};

/// The owners of the Game Script configurations.
struct Configs {
    /// `_settings_newgame.script_config.game`.
    newgame: Slot,
    /// `_settings_game.script_config.game`.
    game: Slot,
}

/// The Game Script configurations; the module's contract.
static CONFIGS: GameState<Configs> = GameState::new(Configs {
    newgame: Slot::EMPTY,
    game: Slot::EMPTY,
});

/// The Game Script configurations.
///
/// # Safety
/// The module's contract: the borrow ends within the entry, before any native call.
#[expect(unsafe_code, reason = "the process-wide slots")]
unsafe fn configs() -> &'static mut Configs {
    // SAFETY: The caller's contract.
    unsafe { &mut *CONFIGS.get() }
}

/// The slot the settings `source` names: `_settings_newgame` for `SSS_FORCE_NEWGAME`,
/// `_settings_game` otherwise.
fn settings_slot(configs: &mut Configs, source: ScriptSettingSource) -> &mut Slot {
    if source == ScriptSettingSource::SSS_FORCE_NEWGAME {
        &mut configs.newgame
    } else {
        &mut configs.game
    }
}

/// `GameConfig::GetConfig`: get the config of the Game Script.
#[expect(unsafe_code, reason = "the process-wide slots")]
pub(crate) fn get_config(source: ScriptSettingSource) -> *mut ScriptConfig {
    let mut source = source;
    if source == ScriptSettingSource::SSS_DEFAULT
        && crate::session::game_mode() == GameMode::GM_MENU
    {
        source = ScriptSettingSource::SSS_FORCE_NEWGAME;
    }

    // SAFETY: The module's contract; the borrow ends with the entry.
    settings_slot(unsafe { configs() }, source).get_or_create(ScriptInfoKind::GAME_INFO)
}

/// `GameConfig::GetConfig` for C++ callers.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_config_get(source: u8) -> *mut ScriptConfig {
    get_config(ScriptSettingSource::from_base(source))
}

/// A settings slot of `Game::ResetConfig`: the current game's, forced to the exact version,
/// for `SSS_FORCE_GAME`, and the new game's for `SSS_FORCE_NEWGAME`. Returns how the slot
/// was left, a `ScriptConfigReset`; when the script was found and `found` is not null, it
/// receives the script's info, `GetInfo()` of the slot, for `Game::info`.
///
/// # Safety
/// `found` is null or writable.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_game_config_reset_settings(
    source: u8,
    found: *mut *mut ScriptInfo,
) -> u8 {
    let source = ScriptSettingSource::from_base(source);
    // SAFETY: The module's contract; the borrow ends with the reset, which calls only the
    // scanner lookup, `Debug` and a load-data release.
    let slot = settings_slot(unsafe { configs() }, source);
    let (reset, info) = reset_slot(slot, source == ScriptSettingSource::SSS_FORCE_GAME);
    if reset == ScriptConfigReset::FOUND && !found.is_null() {
        // SAFETY: A found slot links a live info record; `found` is the caller's.
        unsafe { *found = (*info).shell };
    }
    reset.base()
}

/// The configuration part of `Game::Uninitialize(false)`: reset both settings' slots.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide slots")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_game_config_reset_all() {
    // SAFETY: The module's contract; a release frees load data through a callback that
    // reaches no configuration.
    let configs = unsafe { configs() };
    configs.game.reset();
    configs.newgame.reset();
}

/// The Game Script part of `_settings_game = _settings_newgame`: copy the new-game slot if
/// it holds a configuration.
#[expect(unsafe_code, reason = "the process-wide slots")]
pub(crate) fn publish_newgame() {
    // SAFETY: The module's contract; the copy calls nothing.
    let configs = unsafe { configs() };
    configs.game.copy_from(&configs.newgame);
}

/// `_settings_game.script_config.game.reset()` of `MakeNewgameSettingsLive`.
#[expect(unsafe_code, reason = "the process-wide slots")]
pub(crate) fn reset_game() {
    // SAFETY: As `openttd_rust_game_config_reset_all`.
    unsafe { configs() }.game.reset();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script_config::tests::{free, registry, settings_script, statics};

    /// `Game::ResetConfig`'s slots after a rescan replaced the script's info record: both
    /// slots link the new record, and the current game's reset hands it back for
    /// `Game::info`; the new game's passes no output.
    #[test]
    #[expect(
        unsafe_code,
        reason = "reads the slots' live records and the test's info records"
    )]
    fn reset_settings_relinks_both_slots_to_the_rescanned_info() {
        let _statics = statics();
        openttd_rust_game_config_reset_all();
        let old = settings_script(7, ScriptInfoKind::GAME_INFO, b"Story", 1);
        let before = registry(ScriptInfoKind::GAME_INFO, &[old]);
        for source in [
            ScriptSettingSource::SSS_FORCE_NEWGAME,
            ScriptSettingSource::SSS_FORCE_GAME,
        ] {
            // SAFETY: The slot's live record.
            let config = unsafe { &mut *get_config(source) };
            config.change(Some(b"Story".to_vec()), 1, true);
            assert_eq!(config.info, old);
        }
        // The rescan registers new records and frees the old ones. The new record is
        // allocated while the old one lives, so the two addresses differ.
        let new = settings_script(8, ScriptInfoKind::GAME_INFO, b"Story", 1);
        assert_ne!(new, old);
        free(before, &[old]);
        let after = registry(ScriptInfoKind::GAME_INFO, &[new]);

        let mut found: *mut ScriptInfo = std::ptr::null_mut();
        let game = ScriptSettingSource::SSS_FORCE_GAME;
        // SAFETY: `found` is writable.
        let reset = unsafe { openttd_rust_game_config_reset_settings(game.base(), &raw mut found) };
        assert_eq!(reset, ScriptConfigReset::FOUND.base());
        // SAFETY: The test's live info record.
        let shell = unsafe { (*new).shell };
        assert_eq!(found, shell, "Game::info receives the new record's shell");
        // SAFETY: The slot's live record.
        assert_eq!(unsafe { (*get_config(game)).info }, new);
        let newgame = ScriptSettingSource::SSS_FORCE_NEWGAME;
        // SAFETY: A null `found`.
        let reset = unsafe {
            openttd_rust_game_config_reset_settings(newgame.base(), std::ptr::null_mut())
        };
        assert_eq!(reset, ScriptConfigReset::FOUND.base());
        // SAFETY: The slot's live record.
        assert_eq!(unsafe { (*get_config(newgame)).info }, new);

        openttd_rust_game_config_reset_all();
        free(after, &[new]);
    }
}
