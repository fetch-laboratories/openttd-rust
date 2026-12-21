/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `game_sl.cpp`'s `GSDT` chunk and its table in `compat/game_sl_compat.h`: handles the
//! saveload part of the GameScript's configuration and data. `GSTR` stays native.
//!
//! The table addresses this module's statics, the original's `_game_saveload_*` globals:
//! the original resets only the version for each load, so the name and the settings carry
//! from the load before when a header lacks them. The configuration is the record of
//! `game_config.rs`, reached through the pointer its slot hands out; each borrow of the
//! record or a static ends before the codec, a script frame or a scanner lookup runs, as
//! those reenter neither. Every access is serialized by the game-state mutex.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_null, slc_var, sleg_sstr, sleg_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, autolength, corrupt,
    iterate_array, set_array_index,
};
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::openttd::GameMode;
use crate::script_config::{ScriptConfig, ScriptSettingSource};

/// `_game_saveload_name`.
static GAME_SAVELOAD_NAME: GameState<Vec<u8>> = GameState::new(Vec::new());
/// `_game_saveload_version`.
static GAME_SAVELOAD_VERSION: GameState<i32> = GameState::new(0);
/// `_game_saveload_settings`.
static GAME_SAVELOAD_SETTINGS: GameState<Vec<u8>> = GameState::new(Vec::new());

/// `_game_script_desc`.
fn game_script_desc() -> [SaveLoad; 3] {
    [
        sleg_sstr(b"name", GAME_SAVELOAD_NAME.get(), VarTypes::SLE_STR),
        sleg_sstr(b"settings", GAME_SAVELOAD_SETTINGS.get(), VarTypes::SLE_STR),
        sleg_var(
            b"version",
            GAME_SAVELOAD_VERSION.get().cast(),
            VarTypes::SLE_UINT32,
        ),
    ]
}

/// Original field order for `_game_script_desc`.
static GAME_SCRIPT_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"name"),
    slc_var(b"settings"),
    slc_var(b"version"),
    slc_null(
        1,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
    ),
];

/// `_game_saveload_name`, copied.
#[expect(unsafe_code, reason = "the module's statics")]
fn name() -> Vec<u8> {
    // SAFETY: The module's contract.
    unsafe { (*GAME_SAVELOAD_NAME.get()).clone() }
}

/// `_game_saveload_name = name`.
#[expect(unsafe_code, reason = "the module's statics")]
fn set_name(name: &[u8]) {
    // SAFETY: The module's contract.
    unsafe { (*GAME_SAVELOAD_NAME.get()).clone_from(&name.to_vec()) };
}

/// `_game_saveload_version`.
#[expect(unsafe_code, reason = "the module's statics")]
fn version() -> i32 {
    // SAFETY: The module's contract.
    unsafe { *GAME_SAVELOAD_VERSION.get() }
}

/// `_game_saveload_version = version`.
#[expect(unsafe_code, reason = "the module's statics")]
fn set_version(version: i32) {
    // SAFETY: The module's contract.
    unsafe { *GAME_SAVELOAD_VERSION.get() = version };
}

/// `_game_saveload_settings`, copied.
#[expect(unsafe_code, reason = "the module's statics")]
fn settings() -> Vec<u8> {
    // SAFETY: The module's contract.
    unsafe { (*GAME_SAVELOAD_SETTINGS.get()).clone() }
}

/// The live record of the configuration slot.
#[expect(unsafe_code, reason = "the slot's live record")]
fn record<'a>(config: *mut ScriptConfig) -> &'a mut ScriptConfig {
    // SAFETY: The module's contract: the live record its slot holds; the caller ends the
    // borrow with its statement.
    unsafe { &mut *config }
}

/// `_game_saveload_settings = config->SettingsToString()`.
#[expect(unsafe_code, reason = "the module's statics")]
fn set_settings_from(config: *mut ScriptConfig) {
    let mut settings = Vec::new();
    record(config).settings_to_string(|bytes| settings.extend_from_slice(bytes));
    // SAFETY: The module's contract.
    unsafe { *GAME_SAVELOAD_SETTINGS.get() = settings };
}

/// `config->Change(_game_saveload_name, version, false)`.
fn change_to_saved(config: *mut ScriptConfig, version: i32) {
    record(config).change(Some(name()), version, false);
}

/// `The savegame has an GameScript by the name '{}', version {} which is no longer
/// available.`
fn debug_no_longer_available() {
    debug!(
        script,
        0,
        "The savegame has an GameScript by the name '{}', version {} which is no longer available.",
        Bytes(&name()),
        version()
    );
}

/// `_game_mode == GM_MENU || (_networking && !_network_server)`.
fn is_menu_or_client() -> bool {
    crate::session::game_mode() == GameMode::GM_MENU
        || crate::ai::is_client(crate::script_instance::services().companies())
}

/// `SaveReal_GSDT`: the row of the GameScript.
fn save_real_gsdt(services: &OpenTTDSaveLoadServices) -> Status {
    let config = crate::game_config::get_config(ScriptSettingSource::SSS_DEFAULT);

    if record(config).has_script() {
        let c = record(config);
        set_name(&c.name);
        set_version(c.version);
    } else {
        /* No GameScript is configured for this so store an empty string as name. */
        set_name(b"");
        set_version(-1);
    }

    set_settings_from(config);

    sl_object(services, std::ptr::null_mut(), &game_script_desc())?;
    crate::game::save(services)
}

/// The configuration and data of the GameScript.
pub(super) struct GsdtChunkHandler;

/// The chunk of the configuration and data of the GameScript.
pub(super) static GSDT: GsdtChunkHandler = GsdtChunkHandler;

impl GsdtChunkHandler {
    /// The configuration of the loaded row.
    fn load_config(config: *mut ScriptConfig) {
        let name = name();
        if !name.is_empty() {
            change_to_saved(config, version());
            if !record(config).has_script() {
                /* No version of the GameScript available that can load the data. Try to load the
                 * latest version of the GameScript instead. */
                change_to_saved(config, -1);
                if !record(config).has_script() {
                    if name != b"%_dummy" {
                        debug_no_longer_available();
                        debug!(
                            script,
                            0, "This game will continue to run without GameScript."
                        );
                    } else {
                        debug!(
                            script,
                            0, "The savegame had no GameScript available at the time of saving."
                        );
                        debug!(
                            script,
                            0, "This game will continue to run without GameScript."
                        );
                    }
                } else {
                    debug_no_longer_available();
                    debug!(
                        script,
                        0,
                        "The latest version of that GameScript has been loaded instead, but it'll not get the savegame data as it's incompatible."
                    );
                }
                /* Make sure the GameScript doesn't get the saveload data, as it was not the
                 *  writer of the saveload data in the first place */
                set_version(-1);
            }
        }

        let settings = settings();
        record(config).string_to_settings(&settings);
    }
}

impl RustChunkHandler for GsdtChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"GSDT")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &game_script_desc(), &GAME_SCRIPT_SL_COMPAT)?;

        /* Free all current data */
        let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_GAME);
        record(config).change(None, -1, false);

        if iterate_array(services)? == -1 {
            return Ok(());
        }

        set_version(-1);
        sl_object(services, std::ptr::null_mut(), &slt)?;

        if is_menu_or_client() {
            crate::script_instance::load_empty(services)?;
            if iterate_array(services)? != -1 {
                return Err(corrupt("Too many GameScript configs"));
            }
            return Ok(());
        }

        let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_GAME);
        Self::load_config(config);

        /* Load the GameScript saved data */
        let data = crate::script_instance::load(services, version())?;
        record(config).set_to_load_data(data);

        if iterate_array(services)? != -1 {
            return Err(corrupt("Too many GameScript configs"));
        }
        Ok(())
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &game_script_desc())?;
        set_array_index(0);
        autolength(services, || save_real_gsdt(services))
    }
}

#[cfg(test)]
mod tests;
