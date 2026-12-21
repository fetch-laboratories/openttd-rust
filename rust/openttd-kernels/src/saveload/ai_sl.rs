/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `ai_sl.cpp` and `compat/ai_sl_compat.h`: handles the saveload part of the AIs, the `AIPL`
//! chunk.
//!
//! The tables address this module's statics, the original's `_ai_saveload_*` globals: the
//! original resets only the version and `is_random` for each row, so the name and the
//! settings carry from the row or the load before when a header lacks them. The
//! configurations are the records of `ai_config.rs`, reached through the pointers its slots
//! hand out; each borrow of a record or a static ends before the codec, a script frame or a
//! scanner lookup runs, as those reenter neither. Every access is serialized by the
//! game-state mutex.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_var, sleg_condsstr, sleg_condvar, sleg_sstr,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, autolength, corrupt,
    iterate_array, set_array_index,
};
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::openttd::GameMode;
use crate::script_config::{ScriptConfig, ScriptSettingSource};

/// `_ai_saveload_name`.
static AI_SAVELOAD_NAME: GameState<Vec<u8>> = GameState::new(Vec::new());
/// `_ai_saveload_version`.
static AI_SAVELOAD_VERSION: GameState<i32> = GameState::new(0);
/// `_ai_saveload_settings`.
static AI_SAVELOAD_SETTINGS: GameState<Vec<u8>> = GameState::new(Vec::new());
/// `_ai_saveload_is_random`.
static AI_SAVELOAD_IS_RANDOM: GameState<bool> = GameState::new(false);

/// `_ai_company_desc`.
fn ai_company_desc() -> [SaveLoad; 4] {
    [
        sleg_sstr(b"name", AI_SAVELOAD_NAME.get(), VarTypes::SLE_STR),
        sleg_sstr(b"settings", AI_SAVELOAD_SETTINGS.get(), VarTypes::SLE_STR),
        sleg_condvar(
            b"version",
            AI_SAVELOAD_VERSION.get().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_108,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"is_random",
            AI_SAVELOAD_IS_RANDOM.get().cast(),
            VarTypes::SLE_BOOL,
            SaveLoadVersion::SLV_136,
            SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
        ),
    ]
}

/// `_ai_running_desc`.
fn ai_running_desc() -> [SaveLoad; 3] {
    [
        sleg_condsstr(
            b"running_name",
            AI_SAVELOAD_NAME.get(),
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condsstr(
            b"running_settings",
            AI_SAVELOAD_SETTINGS.get(),
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"running_version",
            AI_SAVELOAD_VERSION.get().cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// Original field order for `_ai_company_desc`.
static AI_COMPANY_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"name"),
    slc_var(b"settings"),
    slc_var(b"version"),
    slc_var(b"is_random"),
];

/// `_ai_saveload_name`, copied.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn name() -> Vec<u8> {
    // SAFETY: The module's contract.
    unsafe { (*AI_SAVELOAD_NAME.get()).clone() }
}

/// `_ai_saveload_name = name`.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn set_name(name: &[u8]) {
    // SAFETY: The module's contract.
    unsafe { (*AI_SAVELOAD_NAME.get()).clone_from(&name.to_vec()) };
}

/// `_ai_saveload_version`.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn version() -> i32 {
    // SAFETY: The module's contract.
    unsafe { *AI_SAVELOAD_VERSION.get() }
}

/// `_ai_saveload_version = version`.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn set_version(version: i32) {
    // SAFETY: The module's contract.
    unsafe { *AI_SAVELOAD_VERSION.get() = version };
}

/// `_ai_saveload_settings`, copied.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn settings() -> Vec<u8> {
    // SAFETY: The module's contract.
    unsafe { (*AI_SAVELOAD_SETTINGS.get()).clone() }
}

/// `_ai_saveload_is_random`.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn is_random() -> bool {
    // SAFETY: The module's contract.
    unsafe { *AI_SAVELOAD_IS_RANDOM.get() }
}

/// `_ai_saveload_is_random = is_random`.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn set_is_random(is_random: bool) {
    // SAFETY: The module's contract.
    unsafe { *AI_SAVELOAD_IS_RANDOM.get() = is_random };
}

/// The live record of a configuration slot.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn record<'a>(config: *mut ScriptConfig) -> &'a mut ScriptConfig {
    // SAFETY: The module's contract: a live record its slot holds; the caller ends the
    // borrow with its statement.
    unsafe { &mut *config }
}

/// `_ai_saveload_settings = config->SettingsToString()`.
#[expect(
    unsafe_code,
    reason = "the module's statics and the slots' live records"
)]
fn set_settings_from(config: *mut ScriptConfig) {
    let mut settings = Vec::new();
    record(config).settings_to_string(|bytes| settings.extend_from_slice(bytes));
    // SAFETY: The module's contract.
    unsafe { *AI_SAVELOAD_SETTINGS.get() = settings };
}

/// `config->Change(_ai_saveload_name, version, false)`.
fn change_to_saved(config: *mut ScriptConfig, version: i32) {
    record(config).change(Some(name()), version, false);
}

/// `config->HasScript()`.
fn has_script(config: *mut ScriptConfig) -> bool {
    record(config).has_script()
}

/// `config->StringToSettings(_ai_saveload_settings)`.
fn string_to_settings(config: *mut ScriptConfig) {
    let settings = settings();
    record(config).string_to_settings(&settings);
}

/// `The savegame has an AI by the name '{}', version {} which is no longer available.`
fn debug_no_longer_available() {
    debug!(
        script,
        0,
        "The savegame has an AI by the name '{}', version {} which is no longer available.",
        Bytes(&name()),
        version()
    );
}

/// `_networking && !_network_server`.
fn is_client() -> bool {
    crate::ai::is_client(crate::script_instance::services().companies())
}

/// `Company::IsValidAiID(index)`.
fn is_valid_ai_id(index: CompanyID) -> bool {
    crate::ai::is_valid_ai_id(crate::script_instance::services().companies(), index)
}

/// `SaveReal_AIPL`: the row of company `index`.
fn save_real_aipl(services: &OpenTTDSaveLoadServices, index: CompanyID) -> Status {
    let mut config = crate::ai_config::get_config(index, ScriptSettingSource::SSS_FORCE_GAME);

    if has_script(config) {
        let c = record(config);
        set_name(&c.name);
        set_version(c.version);
    } else {
        /* No AI is configured for this so store an empty string as name. */
        set_name(b"");
        set_version(-1);
    }

    set_settings_from(config);

    sl_object(services, std::ptr::null_mut(), &ai_company_desc())?;

    if !is_valid_ai_id(index) {
        return Ok(());
    }

    /* If the AI was active, store its data too */
    config = crate::ai_config::get_config(index, ScriptSettingSource::SSS_DEFAULT);
    let c = record(config);
    set_name(&c.name);
    set_version(c.version);
    set_settings_from(config);

    sl_object(services, std::ptr::null_mut(), &ai_running_desc())?;
    crate::ai::save(services, index)
}

/// The settings of the AIs.
pub(super) struct AiplChunkHandler;

/// The chunk of the settings of the AIs.
pub(super) static AIPL: AiplChunkHandler = AiplChunkHandler;

impl AiplChunkHandler {
    /// The row of `index` in the menu or on a network client: its running data is read and
    /// dropped.
    fn load_empty_row(services: &OpenTTDSaveLoadServices, index: CompanyID) -> Status {
        if is_valid_ai_id(index) {
            sl_object(services, std::ptr::null_mut(), &ai_running_desc())?;
            crate::script_instance::load_empty(services)?;
        }
        Ok(())
    }

    /// The configuration of the row of `index`.
    fn load_config(index: CompanyID) {
        let config = crate::ai_config::get_config(index, ScriptSettingSource::SSS_FORCE_GAME);
        let name = name();
        if name.is_empty() || is_random() {
            /* A random AI. */
            record(config).change(None, -1, false);
        } else {
            change_to_saved(config, version());
            if !has_script(config) {
                /* No version of the AI available. Try to configure the
                 * latest version of the AI instead. */
                change_to_saved(config, -1);
                if !has_script(config) {
                    if name != b"%_dummy" {
                        debug_no_longer_available();
                        debug!(script, 0, "Configuration switched to Random AI.");
                    }
                } else {
                    debug_no_longer_available();
                    debug!(
                        script,
                        0, "The latest version of that AI has been configured instead"
                    );
                }
            }
        }
        string_to_settings(config);
    }

    /// The running AI of the row of `index`: its configuration and its saved data.
    fn load_running(services: &OpenTTDSaveLoadServices, index: CompanyID) -> Status {
        /* Load the AI saved data */
        sl_object(services, std::ptr::null_mut(), &ai_running_desc())?;

        let config: *mut ScriptConfig = crate::ai_config::load_running(index);
        change_to_saved(config, version());
        if !has_script(config) {
            /* No version of the AI available that can load the data. Try to load the
             * latest version of the AI instead. */
            change_to_saved(config, -1);
            if !has_script(config) {
                if name() != b"%_dummy" {
                    debug_no_longer_available();
                    debug!(script, 0, "A random other AI will be loaded in its place.");
                } else {
                    debug!(
                        script,
                        0, "The savegame had no AIs available at the time of saving."
                    );
                    debug!(script, 0, "A random available AI will be loaded now.");
                }
            } else {
                debug_no_longer_available();
                debug!(
                    script,
                    0,
                    "The latest version of that AI has been loaded instead, but it'll not get the savegame data as it's incompatible."
                );
            }
            /* Make sure the AI doesn't get the saveload data, as it was not the
             *  writer of the saveload data in the first place */
            set_version(-1);
        }
        string_to_settings(config);
        let data = crate::script_instance::load(services, version())?;
        record(config).set_to_load_data(data);
        Ok(())
    }
}

impl RustChunkHandler for AiplChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"AIPL")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ai_company_desc(), &AI_COMPANY_SL_COMPAT)?;

        /* Free all current data */
        let mut c = CompanyID::Begin;
        while c < MAX_COMPANIES {
            let config = crate::ai_config::get_config(c, ScriptSettingSource::SSS_FORCE_GAME);
            record(config).change(None, -1, false);
            c.increment();
        }

        loop {
            // `(CompanyID)SlIterateArray() != (CompanyID)-1`: both sides are truncated to
            // the company's `uint8_t`.
            let index = CompanyID::from_base(iterate_array(services)? as u8);
            if index == CompanyID::from_base(u8::MAX) {
                break;
            }
            if index >= MAX_COMPANIES {
                return Err(corrupt("Too many AI configs"));
            }

            set_is_random(false);
            set_version(-1);
            sl_object(services, std::ptr::null_mut(), &slt)?;

            if crate::session::game_mode() == GameMode::GM_MENU || is_client() {
                Self::load_empty_row(services, index)?;
                continue;
            }

            Self::load_config(index);

            if !is_valid_ai_id(index) {
                continue;
            }

            Self::load_running(services, index)?;
        }
        Ok(())
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ai_company_desc())?;

        let mut i = CompanyID::Begin;
        while i < MAX_COMPANIES {
            set_array_index(u32::from(i.base()));
            autolength(services, || save_real_aipl(services, i))?;
            i.increment();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
