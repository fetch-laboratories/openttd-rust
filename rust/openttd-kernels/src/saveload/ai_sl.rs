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
use std::mem::offset_of;

/// The original's `_ai_saveload_*` globals, which the tables address in place.
struct Globals {
    /// `_ai_saveload_name`.
    name: Vec<u8>,
    /// `_ai_saveload_version`.
    version: i32,
    /// `_ai_saveload_settings`.
    settings: Vec<u8>,
    /// `_ai_saveload_is_random`.
    is_random: bool,
}

/// The `_ai_saveload_*` globals.
static GLOBALS: GameState<Globals> = GameState::new(Globals {
    name: Vec::new(),
    version: 0,
    settings: Vec::new(),
    is_random: false,
});

/// The address of the global at `offset` of [`GLOBALS`].
fn global<T>(offset: usize) -> *mut T {
    GLOBALS.get().wrapping_byte_add(offset).cast()
}

/// Run `f` on the globals. The borrow ends before `f` returns; `f` calls no codec, script
/// or scanner entry.
#[expect(unsafe_code, reason = "the module's process-wide globals")]
fn with_globals<R>(f: impl FnOnce(&mut Globals) -> R) -> R {
    // SAFETY: Serialized by the game-state mutex; the borrow is local to `f`, which reaches
    // no table that addresses the globals.
    f(unsafe { &mut *GLOBALS.get() })
}

/// `_ai_company_desc`.
fn ai_company_desc() -> [SaveLoad; 4] {
    [
        sleg_sstr(
            b"name",
            global(offset_of!(Globals, name)),
            VarTypes::SLE_STR,
        ),
        sleg_sstr(
            b"settings",
            global(offset_of!(Globals, settings)),
            VarTypes::SLE_STR,
        ),
        sleg_condvar(
            b"version",
            global::<i32>(offset_of!(Globals, version)).cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_108,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"is_random",
            global::<bool>(offset_of!(Globals, is_random)).cast(),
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
            global(offset_of!(Globals, name)),
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condsstr(
            b"running_settings",
            global(offset_of!(Globals, settings)),
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_AI_LOCAL_CONFIG,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"running_version",
            global::<i32>(offset_of!(Globals, version)).cast(),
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

/// `_ai_saveload_name.empty()`.
fn name_is_empty() -> bool {
    with_globals(|g| g.name.is_empty())
}

/// `_ai_saveload_name == "%_dummy"`.
fn name_is_dummy() -> bool {
    with_globals(|g| g.name == b"%_dummy")
}

/// `_ai_saveload_name = config->GetName()` and `_ai_saveload_version = config->GetVersion()`.
fn set_name_and_version_from(config: *mut ScriptConfig) {
    with_record(config, |c| {
        with_globals(|g| {
            g.name.clear();
            g.name.extend_from_slice(&c.name);
            g.version = c.version;
        });
    });
}

/// `_ai_saveload_name.clear()`.
fn clear_name() {
    with_globals(|g| g.name.clear());
}

/// `_ai_saveload_version`.
fn version() -> i32 {
    with_globals(|g| g.version)
}

/// `_ai_saveload_version = version`.
fn set_version(version: i32) {
    with_globals(|g| g.version = version);
}

/// `_ai_saveload_is_random`.
fn is_random() -> bool {
    with_globals(|g| g.is_random)
}

/// `_ai_saveload_is_random = is_random`.
fn set_is_random(is_random: bool) {
    with_globals(|g| g.is_random = is_random);
}

/// Run `f` on the live record a configuration slot holds. The borrow ends before `f`
/// returns; `f` reaches the record's scanner and nothing that reaches the record.
#[expect(unsafe_code, reason = "the slots' live records")]
fn with_record<R>(config: *mut ScriptConfig, f: impl FnOnce(&mut ScriptConfig) -> R) -> R {
    // SAFETY: The module's contract: a live record its slot holds, which no other borrow
    // reaches during `f`.
    f(unsafe { &mut *config })
}

/// `_ai_saveload_settings = config->SettingsToString()`.
fn set_settings_from(config: *mut ScriptConfig) {
    with_globals(|g| {
        g.settings.clear();
        with_record(config, |c| {
            c.settings_to_string(|bytes| g.settings.extend_from_slice(bytes));
        });
    });
}

/// `config->Change(_ai_saveload_name, version, false)`.
fn change_to_saved(config: *mut ScriptConfig, version: i32) {
    let name = with_globals(|g| g.name.clone());
    with_record(config, |c| c.change(Some(name), version, false));
}

/// `config->HasScript()`.
fn has_script(config: *mut ScriptConfig) -> bool {
    with_record(config, |c| c.has_script())
}

/// `config->StringToSettings(_ai_saveload_settings)`.
fn string_to_settings(config: *mut ScriptConfig) {
    with_globals(|g| with_record(config, |c| c.string_to_settings(&g.settings)));
}

/// `The savegame has an AI by the name '{}', version {} which is no longer available.`
fn debug_no_longer_available() {
    with_globals(|g| {
        debug!(
            script,
            0,
            "The savegame has an AI by the name '{}', version {} which is no longer available.",
            Bytes(&g.name),
            g.version
        );
    });
}

/// `_networking && !_network_server`.
fn is_client() -> bool {
    crate::ai::is_client(crate::script_instance::services().companies())
}

/// `Company::IsValidAiID(index)`.
fn is_valid_ai_id(index: CompanyID) -> bool {
    crate::company_base::is_valid_ai_id(crate::script_instance::services().companies(), index)
}

/// `SaveReal_AIPL`: the row of company `index`.
fn save_real_aipl(services: &OpenTTDSaveLoadServices, index: CompanyID) -> Status {
    let mut config = crate::ai_config::get_config(index, ScriptSettingSource::SSS_FORCE_GAME);

    if has_script(config) {
        set_name_and_version_from(config);
    } else {
        /* No AI is configured for this so store an empty string as name. */
        clear_name();
        set_version(-1);
    }

    set_settings_from(config);

    sl_object(services, std::ptr::null_mut(), &ai_company_desc())?;

    if !is_valid_ai_id(index) {
        return Ok(());
    }

    /* If the AI was active, store its data too */
    config = crate::ai_config::get_config(index, ScriptSettingSource::SSS_DEFAULT);
    set_name_and_version_from(config);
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
        if name_is_empty() || is_random() {
            /* A random AI. */
            with_record(config, |c| c.change(None, -1, false));
        } else {
            change_to_saved(config, version());
            if !has_script(config) {
                /* No version of the AI available. Try to configure the
                 * latest version of the AI instead. */
                change_to_saved(config, -1);
                if has_script(config) {
                    debug_no_longer_available();
                    debug!(
                        script,
                        0, "The latest version of that AI has been configured instead"
                    );
                } else if !name_is_dummy() {
                    debug_no_longer_available();
                    debug!(script, 0, "Configuration switched to Random AI.");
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
            if has_script(config) {
                debug_no_longer_available();
                debug!(
                    script,
                    0,
                    "The latest version of that AI has been loaded instead, but it'll not get the savegame data as it's incompatible."
                );
            } else if name_is_dummy() {
                debug!(
                    script,
                    0, "The savegame had no AIs available at the time of saving."
                );
                debug!(script, 0, "A random available AI will be loaded now.");
            } else {
                debug_no_longer_available();
                debug!(script, 0, "A random other AI will be loaded in its place.");
            }
            /* Make sure the AI doesn't get the saveload data, as it was not the
             *  writer of the saveload data in the first place */
            set_version(-1);
        }
        string_to_settings(config);
        let data = crate::script_instance::load(services, version())?;
        with_record(config, |c| c.set_to_load_data(data));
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
            with_record(config, |c| c.change(None, -1, false));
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
