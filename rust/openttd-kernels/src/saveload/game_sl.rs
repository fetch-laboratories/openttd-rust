/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `game_sl.cpp` and its tables in `compat/game_sl_compat.h`: handles the saveload part of the
//! `GameScript`s, their strings (`GSTR`) and their configuration and data (`GSDT`).
//!
//! `GSTR` loads and saves the raw strings of `game_text.rs`. Each row loads into a local language
//! that is added once it is complete, so what a broken file held before the fault stays.
//!
//! The tables address this module's statics, the original's `_game_saveload_*` globals: the
//! original resets only the version for each load, so the name, the settings, the line and the
//! count of lines carry from before when a header lacks them. The configuration is the record of
//! `game_config.rs`, reached through the pointer its slot hands out; each borrow of the
//! record or a static ends before the codec, a script frame or a scanner lookup runs, as
//! those reenter neither. Every access is serialized by the game-state mutex.
#![deny(unsafe_code)]

use super::chunks::{RustChunkHandler, chunk};
use super::descriptor::{
    LoadDescription, SaveLoad, SaveLoadCompat, StructHandler, slc_null, slc_var, sle_sstr,
    sleg_condvar, sleg_sstr, sleg_structlist, sleg_var, tables,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    OpenTTDSaveLoadServices, SL_STATUS_EXCEPTION, SaveLoadVersion, Status, VarTypes, autolength,
    corrupt, get_struct_list_length, iterate_array, next_row, set_array_index,
    set_struct_list_length, version_before,
};
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::game_text::{self, LanguageStrings};
use crate::openttd::GameMode;
use crate::script_config::{ScriptConfig, ScriptSettingSource};
use openttd_strgen::strgen_base::Fatal;
use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::LazyLock;

/// The original's `_game_saveload_*` globals, which the tables address in place.
struct Globals {
    /// `_game_saveload_name`.
    name: Vec<u8>,
    /// `_game_saveload_version`.
    version: i32,
    /// `_game_saveload_settings`.
    settings: Vec<u8>,
    /// `_game_saveload_string`.
    string: Vec<u8>,
    /// `_game_saveload_strings`.
    strings: u32,
}

/// The `_game_saveload_*` globals.
static GLOBALS: GameState<Globals> = GameState::new(Globals {
    name: Vec::new(),
    version: 0,
    settings: Vec::new(),
    string: Vec::new(),
    strings: 0,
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

/// `_game_script_desc`.
fn game_script_desc() -> [SaveLoad; 3] {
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
        sleg_var(
            b"version",
            global::<i32>(offset_of!(Globals, version)).cast(),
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

/// `SlGameLanguageString`: the lines of a [`LanguageStrings`].
struct SlGameLanguageString(LoadDescription);

static GAME_LANGUAGE_STRING: SlGameLanguageString = SlGameLanguageString(LoadDescription::new());

/// `SlGameLanguageString::description`.
static GAME_LANGUAGE_STRING_DESC: LazyLock<[SaveLoad; 1]> = LazyLock::new(|| {
    [sleg_sstr(
        b"string",
        global(offset_of!(Globals, string)),
        VarTypes::SLE_STR
            .or(VarTypes::SLF_ALLOW_CONTROL)
            .or(VarTypes::SLF_REPLACE_TABCRLF),
    )]
});

/// Original field order for `SlGameLanguageString`.
static GAME_LANGUAGE_STRING_SL_COMPAT: [SaveLoadCompat; 1] = [slc_var(b"string")];

impl StructHandler for SlGameLanguageString {
    #[expect(unsafe_code, reason = "reads the saved language's lines in place")]
    fn save(&self, services: &OpenTTDSaveLoadServices, ls: *mut c_void) -> Status {
        let ls = ls.cast::<LanguageStrings>();
        // SAFETY: The table's object is a live language, which nothing changes while it is saved;
        // each borrow ends with its statement, before the codec runs.
        let length = unsafe { (&*ls).lines.len() };
        set_struct_list_length(services, length);

        for i in 0..length {
            // SAFETY: As above.
            with_globals(|g| g.string.clone_from(unsafe { &(&*ls).lines[i] }));
            sl_object(services, std::ptr::null_mut(), self.description())?;
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "appends to the loaded language's lines")]
    fn load(&self, services: &OpenTTDSaveLoadServices, ls: *mut c_void) -> Status {
        let ls = ls.cast::<LanguageStrings>();
        let length = if version_before(SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH) {
            with_globals(|g| g.strings) as usize
        } else {
            get_struct_list_length(services, u32::MAX as usize)?
        };

        for _ in 0..length {
            sl_object(services, std::ptr::null_mut(), self.0.get())?;
            let string = with_globals(|g| g.string.clone());
            // SAFETY: The table's object is a live language; the borrow ends with the statement.
            unsafe { &mut (*ls).lines }.push(string);
        }
        Ok(())
    }

    tables!(&*GAME_LANGUAGE_STRING_DESC, &GAME_LANGUAGE_STRING_SL_COMPAT);
}

/// `_game_language_desc`.
fn game_language_desc() -> [SaveLoad; 3] {
    [
        sle_sstr(
            b"language",
            offset_of!(LanguageStrings, language),
            VarTypes::SLE_STR,
        ),
        sleg_condvar(
            b"count",
            global::<u32>(offset_of!(Globals, strings)).cast(),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_SAVELOAD_LIST_LENGTH,
        ),
        sleg_structlist(b"strings", &GAME_LANGUAGE_STRING),
    ]
}

/// Original field order for `_game_language_desc`.
static GAME_LANGUAGE_SL_COMPAT: [SaveLoadCompat; 3] =
    [slc_var(b"language"), slc_var(b"count"), slc_var(b"strings")];

/// The strings of the `GameScript`.
pub(super) struct GstrChunkHandler;

/// The chunk of the strings of the `GameScript`.
pub(super) static GSTR: GstrChunkHandler = GstrChunkHandler;

impl RustChunkHandler for GstrChunkHandler {
    chunk!(b"GSTR", CH_TABLE);

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt =
            sl_compat_table_header(services, &game_language_desc(), &GAME_LANGUAGE_SL_COMPAT)?;

        game_text::start_load();

        while next_row(services)?.is_some() {
            let mut ls = LanguageStrings::default();
            sl_object(services, (&raw mut ls).cast(), &slt)?;
            game_text::add_loaded(ls);
        }

        /* The compiler's exception leaves the load without `SlError`. */
        game_text::finish_load().map_err(|Fatal| SL_STATUS_EXCEPTION)
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let desc = game_language_desc();
        sl_table_header(services, &desc)?;

        let (raw_strings, count) = game_text::raw_strings();
        for (index, i) in (0..count).zip(0..) {
            set_array_index(i);
            sl_object(services, raw_strings.wrapping_add(index).cast(), &desc)?;
        }
        Ok(())
    }
}

/// `_game_saveload_name.empty()`.
fn name_is_empty() -> bool {
    with_globals(|g| g.name.is_empty())
}

/// `_game_saveload_name == "%_dummy"`.
fn name_is_dummy() -> bool {
    with_globals(|g| g.name == b"%_dummy")
}

/// `_game_saveload_name = config->GetName()` and `_game_saveload_version = config->GetVersion()`.
fn set_name_and_version_from(config: *mut ScriptConfig) {
    with_record(config, |c| {
        with_globals(|g| {
            g.name.clear();
            g.name.extend_from_slice(&c.name);
            g.version = c.version;
        });
    });
}

/// `_game_saveload_name.clear()`.
fn clear_name() {
    with_globals(|g| g.name.clear());
}

/// `_game_saveload_version`.
fn version() -> i32 {
    with_globals(|g| g.version)
}

/// `_game_saveload_version = version`.
fn set_version(version: i32) {
    with_globals(|g| g.version = version);
}

/// Run `f` on the live record a configuration slot holds. The borrow ends before `f`
/// returns; `f` reaches the record's scanner and nothing that reaches the record.
#[expect(unsafe_code, reason = "the slots' live records")]
fn with_record<R>(config: *mut ScriptConfig, f: impl FnOnce(&mut ScriptConfig) -> R) -> R {
    // SAFETY: The module's contract: a live record its slot holds, which no other borrow
    // reaches during `f`.
    f(unsafe { &mut *config })
}

/// `_game_saveload_settings = config->SettingsToString()`.
fn set_settings_from(config: *mut ScriptConfig) {
    with_globals(|g| {
        g.settings.clear();
        with_record(config, |c| {
            c.settings_to_string(|bytes| g.settings.extend_from_slice(bytes));
        });
    });
}

/// `config->Change(_game_saveload_name, version, false)`.
fn change_to_saved(config: *mut ScriptConfig, version: i32) {
    let name = with_globals(|g| g.name.clone());
    with_record(config, |c| c.change(Some(name), version, false));
}

/// `The savegame has an GameScript by the name '{}', version {} which is no longer
/// available.`
fn debug_no_longer_available() {
    with_globals(|g| {
        debug!(
            script,
            0,
            "The savegame has an GameScript by the name '{}', version {} which is no longer available.",
            Bytes(&g.name),
            g.version
        );
    });
}

/// `_game_mode == GM_MENU || (_networking && !_network_server)`.
fn is_menu_or_client() -> bool {
    crate::session::game_mode() == GameMode::GM_MENU
        || crate::ai::is_client(crate::script_instance::services().companies())
}

/// `SaveReal_GSDT`: the row of the `GameScript`.
fn save_real_gsdt(services: &OpenTTDSaveLoadServices) -> Status {
    let config = crate::game_config::get_config(ScriptSettingSource::SSS_DEFAULT);

    if with_record(config, |c| c.has_script()) {
        set_name_and_version_from(config);
    } else {
        /* No GameScript is configured for this so store an empty string as name. */
        clear_name();
        set_version(-1);
    }

    set_settings_from(config);

    sl_object(services, std::ptr::null_mut(), &game_script_desc())?;
    crate::game::save(services)
}

/// The configuration and data of the `GameScript`.
pub(super) struct GsdtChunkHandler;

/// The chunk of the configuration and data of the `GameScript`.
pub(super) static GSDT: GsdtChunkHandler = GsdtChunkHandler;

impl GsdtChunkHandler {
    /// The configuration of the loaded row.
    fn load_config(config: *mut ScriptConfig) {
        if !name_is_empty() {
            change_to_saved(config, version());
            if !with_record(config, |c| c.has_script()) {
                /* No version of the GameScript available that can load the data. Try to load the
                 * latest version of the GameScript instead. */
                change_to_saved(config, -1);
                if with_record(config, |c| c.has_script()) {
                    debug_no_longer_available();
                    debug!(
                        script,
                        0,
                        "The latest version of that GameScript has been loaded instead, but it'll not get the savegame data as it's incompatible."
                    );
                } else if name_is_dummy() {
                    debug!(
                        script,
                        0, "The savegame had no GameScript available at the time of saving."
                    );
                    debug!(
                        script,
                        0, "This game will continue to run without GameScript."
                    );
                } else {
                    debug_no_longer_available();
                    debug!(
                        script,
                        0, "This game will continue to run without GameScript."
                    );
                }
                /* Make sure the GameScript doesn't get the saveload data, as it was not the
                 *  writer of the saveload data in the first place */
                set_version(-1);
            }
        }

        with_globals(|g| with_record(config, |c| c.string_to_settings(&g.settings)));
    }
}

impl RustChunkHandler for GsdtChunkHandler {
    chunk!(b"GSDT", CH_TABLE);

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &game_script_desc(), &GAME_SCRIPT_SL_COMPAT)?;

        /* Free all current data */
        let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_GAME);
        with_record(config, |c| c.change(None, -1, false));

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
        with_record(config, |c| c.set_to_load_data(data));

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
