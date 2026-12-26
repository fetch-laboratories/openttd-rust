/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The configuration files `openttd.cfg`, `private.cfg`, `secrets.cfg` and `favs.cfg`
//! (`settings.cpp`): reading, converting and writing them, and the `NewGRF` presets.
//!
//! Contract: as the parent module's. A load and a save read their files into locals of their
//! own. No borrow of a static, a configuration of a script or a `NewGRF` spans a call into C++:
//! an error message, the scan of a `NewGRF`, or the picker and badge lists, which their windows
//! own.

use super::{
    PRIVATE_SETTING_TABLES, Part, SECRET_SETTING_TABLES, handle_setting_descs, ini_load_settings,
    ini_save_settings, object_of, parse_bool, parse_int_list, parse_one_of_many,
    remove_entries_from_ini, take_errors, text,
};
use crate::base_media_base::Set;
use crate::base_media_graphics::{GraphicsSet, INI_DATA};
use crate::byte_strings::{array_as_hex, hex_as_array};
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_func::fio_check_file_exists;
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::genworld::{
    CUSTOM_SEA_LEVEL_MIN_PERCENTAGE, CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY, LandscapeGenerator,
};
use crate::industrytype::NativeVec;
use crate::ini::save_to_disk;
use crate::ini_type::{IniGroup, IniItem, IniLoadFile};
use crate::integer::parse_integer;
use crate::network_config::NETWORK_MAX_GRF_COUNT;
use crate::network_internal::StringList;
use crate::network_type::ServerGameType;
use crate::newgrf_config::{
    self, FindGRFConfigMode, GRFConfig, GRFConfigFlag, GRFConfigList, GRFStatus, delete_config,
    fill_grf_details, find_grf_config, grf_build_param_list, insert_grf_config, list_at, list_len,
    move_grf_config_list, new_config,
};
use crate::owned_record::Owned;
use crate::script_config::{ScriptConfig, ScriptSettingSource, with_record};
use crate::services::ByteSpan;
use crate::settings_table::services;
use crate::settings_type::{RightClickClose, UseRelayService, settings_client, settings_newgame};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::settings::OLD_GAMEOPT_SETTINGS;
use crate::table::strings::{
    STR_CONFIG_ERROR, STR_CONFIG_ERROR_ARRAY, STR_CONFIG_ERROR_DUPLICATE_GRFID,
    STR_CONFIG_ERROR_INVALID_GRF, STR_CONFIG_ERROR_INVALID_GRF_INCOMPATIBLE,
    STR_CONFIG_ERROR_INVALID_GRF_NOT_FOUND, STR_CONFIG_ERROR_INVALID_GRF_SYSTEM,
    STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN, STR_CONFIG_ERROR_INVALID_GRF_UNSAFE,
    STR_CONFIG_ERROR_INVALID_VALUE, STR_NEWGRF_ERROR_TOO_MANY_NEWGRFS_LOADED,
};
use crate::timer_game_calendar::CalendarTime;
use crate::window_func::is_window_open;
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;

/// `_config_file`: configuration file of `OpenTTD`. C++ reaches it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_config_file")]
pub(crate) static CONFIG_FILE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_private_file`: private configuration file of `OpenTTD`.
pub(crate) static PRIVATE_FILE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_secrets_file`: secrets configuration file of `OpenTTD`.
pub(crate) static SECRETS_FILE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_favs_file`: picker favourites configuration file of `OpenTTD`.
pub(crate) static FAVS_FILE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// A copy of the name of a configuration file.
#[expect(unsafe_code, reason = "a copy of a serialized static")]
pub(crate) fn file_name(file: &GameState<NativeVec<u8>>) -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { &*file.get() }.to_vec()
}

/// `ConfigIniFile(filename)`: an `IniFile` that stores a configuration, read from the disk.
fn config_ini_file(filename: &[u8]) -> IniLoadFile {
    const LIST_GROUP_NAMES: [&[u8]; 7] = [
        b"bans",
        b"newgrf",
        b"servers",
        b"server_bind_addresses",
        b"server_authorized_keys",
        b"rcon_authorized_keys",
        b"admin_authorized_keys",
    ];

    let mut ini = IniLoadFile::new(&LIST_GROUP_NAMES);
    ini.load_from_disk(filename, Subdirectory::NO_DIRECTORY);
    ini
}

/// `IniFileVersion`: ini-file versions.
///
/// Sometimes we move settings between different ini-files, as we need to know when we have to
/// load/remove it from the old versus reading it from the new location. These versions assist
/// with situations like that.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct IniFileVersion(u32);
impl IniFileVersion {
    /// 0: All versions prior to introduction.
    const IFV_0: Self = Self(0);
    /// 1: PR#9298. Moving of settings from `openttd.cfg` to `private.cfg` / `secrets.cfg`.
    const IFV_PRIVATE_SECRETS: Self = Self(1);
    /// 2: PR#9515. Convert `server_advertise` to `server_game_type`.
    const IFV_GAME_TYPE: Self = Self(2);
    /// 3: PR#10610. Store linkgraph update intervals in seconds instead of days.
    const IFV_LINKGRAPH_SECONDS: Self = Self(3);
    /// 4: PR#10762. Move `use_relay_service` to private settings.
    const IFV_NETWORK_PRIVATE_SETTINGS: Self = Self(4);
    /// 5: PR#11143. Renamed values of autosave to be in minutes.
    const IFV_AUTOSAVE_RENAME: Self = Self(5);
    /// 6: PR#10204. Add alternative right click to close windows setting.
    const IFV_RIGHT_CLICK_CLOSE: Self = Self(6);
    /// 7: PR#11927. Remove `generation_seed` from configuration.
    const IFV_REMOVE_GENERATION_SEED: Self = Self(7);
    /// Highest possible ini-file version.
    const IFV_MAX_VERSION: Self = Self(8);
}

/// Current ini-file version of `OpenTTD`.
const INIFILE_VERSION: u32 = IniFileVersion::IFV_MAX_VERSION.0 - 1;

/// `IniLoadSettingList`: loads all items from a `grpname` section into a list. A file without
/// the section leaves the list as it is.
#[expect(unsafe_code, reason = "replaces a list of the game's state")]
fn ini_load_setting_list(ini: &IniLoadFile, grpname: &[u8], list: *mut StringList) {
    let Some(group) = ini.group(grpname) else {
        return;
    };

    let names = group.items().map(|item| &item.name);
    let names = names.filter(|name| !name.is_empty()).cloned().collect();
    // SAFETY: The parent's contract: a live list, which nothing else borrows.
    unsafe { *list = NativeVec::from_vec(names) };
}

/// `IniSaveSettingList`: saves all items from a list into the `grpname` section.
#[expect(unsafe_code, reason = "reads a list of the game's state")]
fn ini_save_setting_list(ini: &mut IniLoadFile, grpname: &[u8], list: *const StringList) {
    let group = ini.get_or_create_group(grpname);
    group.items.clear();

    // SAFETY: The parent's contract: a live list, which nothing below changes.
    for iter in unsafe { &*list } {
        group.get_or_create_item(iter).set_value(b"");
    }
}

/// `ValidateSettings`: checks if any settings are set to incorrect values, and sets them to
/// correct values in that case.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`uint8_t quantity_sea_lakes = CUSTOM_SEA_LEVEL_MIN_PERCENTAGE`"
)]
fn validate_settings() {
    /* Do not allow a custom sea level with the original land generator. */
    let settings = settings_newgame();
    let quantity_sea_lakes = &settings.difficulty.quantity_sea_lakes;
    if settings.game_creation.land_generator.get() == LandscapeGenerator::LG_ORIGINAL
        && u32::from(quantity_sea_lakes.get()) == CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY
    {
        quantity_sea_lakes.set(CUSTOM_SEA_LEVEL_MIN_PERCENTAGE as u8);
    }
}

/// `config->Change(name)`.
fn change(config: *mut ScriptConfig, name: Option<&[u8]>) {
    with_record(config, |config| {
        config.change(name.map(<[u8]>::to_vec), -1, false);
    });
}

/// `config->HasScript()`.
fn has_script(config: *mut ScriptConfig) -> bool {
    with_record(config, |config| config.has_script())
}

/// `if (item.Value().has_value()) config->StringToSettings(*item.Value())`.
fn load_script_settings(config: *mut ScriptConfig, item: &IniItem) {
    if let Some(value) = item.value() {
        with_record(config, |config| config.string_to_settings(value));
    }
}

/// `AILoadConfig`.
fn ai_load_config(ini: &IniLoadFile, grpname: &[u8]) {
    let newgame = |c| crate::ai_config::get_config(c, ScriptSettingSource::SSS_FORCE_NEWGAME);

    /* Clean any configured AI */
    for c in 0..MAX_COMPANIES {
        change(newgame(CompanyID::from_base(c)), None);
    }

    /* If no group exists, return */
    let Some(group) = ini.group(grpname) else {
        return;
    };

    let mut c = 0;
    for item in group.items() {
        let config = newgame(CompanyID::from_base(c));

        change(config, Some(&item.name));
        if !has_script(config) && *item.name != *b"none" {
            debug!(
                script,
                0,
                "The AI by the name '{}' was no longer found, and removed from the list.",
                Bytes(&item.name)
            );
            continue;
        }
        load_script_settings(config, item);
        c += 1;
        if c >= MAX_COMPANIES {
            break;
        }
    }
}

/// `GameLoadConfig`.
fn game_load_config(ini: &IniLoadFile, grpname: &[u8]) {
    let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_NEWGAME);

    /* Clean any configured GameScript */
    change(config, None);

    /* If no group exists, return */
    let Some(item) = ini.group(grpname).and_then(|group| group.items().next()) else {
        return;
    };

    change(config, Some(&item.name));
    if !has_script(config) && *item.name != *b"none" {
        debug!(
            script,
            0,
            "The GameScript by the name '{}' was no longer found, and removed from the list.",
            Bytes(&item.name)
        );
        return;
    }
    load_script_settings(config, item);
}

/// `ShowErrorMessage(GetEncodedString(STR_CONFIG_ERROR), detailed_msg, WL_CRITICAL)`.
fn show_config_error(detailed_msg: &EncodedString) {
    show_error_message(
        &get_encoded_string(STR_CONFIG_ERROR, &[]),
        detailed_msg,
        WarningLevel::WL_CRITICAL,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `ParseInteger<uint32_t>(value, base)`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a number of at most 32 bits, as asked"
)]
fn parse_uint32(value: &[u8], base: u8) -> Option<u32> {
    parse_integer(value, base, 32, false).map(|value| value as u32)
}

/// `STR_CONFIG_ERROR_INVALID_VALUE` of `value`, for the base set of `ini_data`.
#[expect(unsafe_code, reason = "copies the name of a serialized static")]
fn show_invalid_value(value: &[u8]) {
    // SAFETY: The parent's contract; the borrow ends with the copy.
    let name = unsafe { &(*INI_DATA.get()).name }.to_vec();
    let args = [text(value), text(&name)];
    show_config_error(&get_encoded_string(STR_CONFIG_ERROR_INVALID_VALUE, &args));
}

/// `GraphicsSetLoadConfig`: load `BaseGraphics` set selection and configuration.
#[expect(unsafe_code, reason = "changes the members of a serialized static")]
fn graphics_set_load_config(ini: &IniLoadFile) {
    let ini_data = INI_DATA.get();
    let value = |group: &[u8], item: &[u8]| ini.group(group)?.item(item)?.value();

    /* Load old setting first, then new settings. */
    for (group, item) in [
        (&b"misc"[..], &b"graphicsset"[..]),
        (b"graphicsset", b"name"),
    ] {
        if let Some(name) = value(group, item) {
            // SAFETY: The parent's contract, here and below: one store each.
            unsafe { (*ini_data).name = NativeVec::from_vec(name.to_vec()) };
        }
    }

    if let Some(shortname) = value(b"graphicsset", b"shortname").filter(|value| value.len() == 8) {
        match parse_uint32(shortname, 16) {
            // SAFETY: As above.
            Some(val) => unsafe { (*ini_data).shortname = val.swap_bytes() },
            None => show_invalid_value(shortname),
        }
    }

    if let Some(extra_version) = value(b"graphicsset", b"extra_version") {
        match parse_uint32(extra_version, 10) {
            // SAFETY: As above.
            Some(val) => unsafe { (*ini_data).extra_version = val },
            None => show_invalid_value(extra_version),
        }
    }

    if let Some(extra_params) = value(b"graphicsset", b"extra_params") {
        if let Some(params) = parse_int_list(extra_params) {
            // SAFETY: As above.
            unsafe { (*ini_data).extra_params = NativeVec::from_vec(params) };
        } else {
            // SAFETY: As above; the borrow ends with the copy.
            let name = unsafe { &(*ini_data).name }.to_vec();
            show_config_error(&get_encoded_string(STR_CONFIG_ERROR_ARRAY, &[text(&name)]));
        }
    }
}

/// `MakeGRFConfig(*s)`, where `s` is not null.
#[expect(unsafe_code, reason = "copies a config of the scanned list")]
fn copy_config(s: *const GRFConfig) -> Option<*mut GRFConfig> {
    // SAFETY: `find_grf_config` returns null or a live config; the borrow ends with the copy.
    unsafe { s.as_ref() }.map(|s| new_config(s.clone()))
}

/// The configuration that the name of an item describes, `[<grfid>|[<md5sum>|]]<filename>`,
/// which the caller owns, and the file name.
fn make_listed_config(item_name: &[u8]) -> (*mut GRFConfig, &[u8]) {
    let split = |name: &'_ [u8]| name.iter().position(|&c| c == b'|');
    let mut c = None;
    let mut filename = item_name;

    /* Try reading "<grfid>|" and on success, "<md5sum>|". */
    let mut grfid_buf = [0; 4];
    if let Some(grfid_pos) = split(item_name)
        && hex_as_array(&item_name[..grfid_pos], &mut grfid_buf)
    {
        filename = &item_name[grfid_pos + 1..];

        let mut md5sum = [0; crate::md5::MD5_HASH_BYTES];
        let mut has_md5sum = false;
        if let Some(md5sum_pos) = split(filename) {
            has_md5sum = hex_as_array(&filename[..md5sum_pos], &mut md5sum);
            if has_md5sum {
                filename = &filename[md5sum_pos + 1..];
            }
        }

        let grfid = u32::from_le_bytes(grfid_buf);
        if has_md5sum {
            let mode = FindGRFConfigMode::FGCM_EXACT;
            c = copy_config(find_grf_config(grfid, mode, Some(&md5sum), 0));
        }
        if c.is_none() && !fio_check_file_exists(filename, Subdirectory::NEWGRF_DIR) {
            let mode = FindGRFConfigMode::FGCM_NEWEST_VALID;
            c = copy_config(find_grf_config(grfid, mode, None, 0));
        }
    }

    let make = || new_config(GRFConfig::new(NativeVec::from_vec(filename.to_vec())));
    (c.unwrap_or_else(make), filename)
}

/// `GRFLoadConfig`: load a GRF configuration from the group `grpname`, where the GRFs are static
/// for `is_static`. The caller owns the configurations.
#[expect(unsafe_code, reason = "the configurations this function owns")]
fn grf_load_config(ini: &IniLoadFile, grpname: &[u8], is_static: bool) -> GRFConfigList {
    let mut list = GRFConfigList::new();

    let Some(group) = ini.group(grpname) else {
        return list;
    };

    let mut num_grfs = 0;
    for item in group.items() {
        let (c, filename) = make_listed_config(&item.name);

        /* Parse parameters */
        if let Some(value) = item.value().filter(|value| !value.is_empty()) {
            if let Some(params) = parse_int_list(value) {
                // SAFETY: `c` is this function's live configuration until it is freed or
                // inserted, here and below; each borrow ends with its statement.
                unsafe { (*c).set_params(&params) };
            } else {
                show_config_error(&get_encoded_string(
                    STR_CONFIG_ERROR_ARRAY,
                    &[text(filename)],
                ));
            }
        }

        /* Check if item is valid */
        let grf = crate::gfxinit::grf_services();
        let filled = fill_grf_details(grf, c, is_static, Subdirectory::NEWGRF_DIR);
        // SAFETY: As above.
        let (status, flags) = unsafe { ((*c).status, (*c).flags) };
        if !filled || flags.test(GRFConfigFlag::Invalid) {
            let reason = if status == GRFStatus::GCS_NOT_FOUND {
                STR_CONFIG_ERROR_INVALID_GRF_NOT_FOUND
            } else if flags.test(GRFConfigFlag::Unsafe) {
                STR_CONFIG_ERROR_INVALID_GRF_UNSAFE
            } else if flags.test(GRFConfigFlag::System) {
                STR_CONFIG_ERROR_INVALID_GRF_SYSTEM
            } else if flags.test(GRFConfigFlag::Invalid) {
                STR_CONFIG_ERROR_INVALID_GRF_INCOMPATIBLE
            } else {
                STR_CONFIG_ERROR_INVALID_GRF_UNKNOWN
            };

            let filename = if filename.is_empty() {
                &item.name
            } else {
                filename
            };
            let reason = StringParameterData::Integer(reason.base().into());
            show_config_error(&get_encoded_string(
                STR_CONFIG_ERROR_INVALID_GRF,
                &[text(filename), reason],
            ));
            delete_config(c);
            continue;
        }

        /* Check for duplicate GRFID (will also check for duplicate filenames) */
        // SAFETY: As above; the list's configurations are this function's too.
        let same = |gc: &*mut GRFConfig| unsafe { (**gc).ident.grfid == (*c).ident.grfid };
        if let Some(&found) = list.iter().find(|gc| same(gc)) {
            // SAFETY: As above; the borrows end with the encoding.
            let (new, old) = unsafe { (&(*c).filename, &(*found).filename) };
            let args = [text(new), text(old)];
            show_config_error(&get_encoded_string(STR_CONFIG_ERROR_DUPLICATE_GRFID, &args));
            delete_config(c);
            continue;
        }

        if is_static {
            /* Mark file as static to avoid saving in savegame. */
            // SAFETY: As above.
            unsafe { (*c).flags.set(GRFConfigFlag::Static) };
        } else {
            num_grfs += 1;
            if num_grfs > NETWORK_MAX_GRF_COUNT {
                /* Check we will not load more non-static NewGRFs than allowed. This could
                 * trigger issues for game servers. */
                show_config_error(&get_encoded_string(
                    STR_NEWGRF_ERROR_TOO_MANY_NEWGRFS_LOADED,
                    &[],
                ));
                delete_config(c);
                break;
            }
        }

        /* Add item to list */
        let end = list.len();
        insert_grf_config(&raw mut list, end, c);
    }

    list
}

/// `LoadVersionFromConfig`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a number of at most 32 bits, as asked"
)]
fn load_version_from_config(ini: &IniLoadFile) -> IniFileVersion {
    let version_number = ini
        .group(b"version")
        .and_then(|group| group.item(b"ini_version"));
    /* Older ini-file versions don't have this key yet. */
    let Some(version_number) = version_number.and_then(IniItem::value) else {
        return IniFileVersion::IFV_0;
    };

    // `std::from_chars` ignores what follows the number, and leaves the 0 where there is none or
    // one that does not fit.
    let version = crate::integer::parse(version_number, 10, 32, false, false);
    if version.length == 0 {
        return IniFileVersion::IFV_0;
    }
    IniFileVersion(version.value_bits as u32)
}

/// `group.CreateItem(name).SetValue(value)` with the name and the settings of a script.
fn save_script_config(group: &mut IniGroup, config: *mut ScriptConfig) {
    let (name, value) = with_record(config, |config| {
        let mut value = Vec::new();
        config.settings_to_string(|bytes| value.extend_from_slice(bytes));
        let name = if config.has_script() {
            config.name.to_vec()
        } else {
            b"none".to_vec()
        };
        (name, value)
    });
    group.create_item(&name).set_value(&value);
}

/// `AISaveConfig`.
fn ai_save_config(ini: &mut IniLoadFile, grpname: &[u8]) {
    let group = ini.get_or_create_group(grpname);
    group.items.clear();

    for c in 0..MAX_COMPANIES {
        let newgame = ScriptSettingSource::SSS_FORCE_NEWGAME;
        let config = crate::ai_config::get_config(CompanyID::from_base(c), newgame);
        save_script_config(group, config);
    }
}

/// `GameSaveConfig`.
fn game_save_config(ini: &mut IniLoadFile, grpname: &[u8]) {
    let group = ini.get_or_create_group(grpname);
    group.items.clear();

    let config = crate::game_config::get_config(ScriptSettingSource::SSS_FORCE_NEWGAME);
    save_script_config(group, config);
}

/// `SaveVersionInConfig`: save the version of `OpenTTD` to the ini file.
fn save_version_in_config(ini: &mut IniLoadFile) {
    let revision = crate::rev::revision(services().shared);
    let newgrf_version = format!("{:08X}", revision.newgrf_version);
    let ini_version = INIFILE_VERSION.to_string();

    let group = ini.get_or_create_group(b"version");
    for (name, value) in [
        ("version_string", revision.revision()),
        ("version_number", newgrf_version.as_bytes()),
        ("ini_version", ini_version.as_bytes()),
    ] {
        group.get_or_create_item(name.as_bytes()).set_value(value);
    }
}

/// `GraphicsSetSaveConfig`: save `BaseGraphics` set selection and configuration.
#[expect(unsafe_code, reason = "reads the used set and the config it owns")]
fn graphics_set_save_config(ini: &mut IniLoadFile) {
    // SAFETY: The parent's contract: null or a live set, which nothing below changes.
    let Some(used_set) = (unsafe { GraphicsSet::media().get_used_set().as_ref() }) else {
        return;
    };

    let group = ini.get_or_create_group(b"graphicsset");
    group.items.clear();

    let shortname = format!("{:08X}", used_set.base.shortname.swap_bytes());
    group
        .get_or_create_item(b"name")
        .set_value(&used_set.base.name);
    group
        .get_or_create_item(b"shortname")
        .set_value(shortname.as_bytes());

    // SAFETY: As above, of the set's config.
    let extra_cfg = unsafe { used_set.extra_cfg.as_ref() };
    if let Some(extra_cfg) = extra_cfg.filter(|extra_cfg| !extra_cfg.param.is_empty()) {
        let version = extra_cfg.version.to_string();
        let params = grf_build_param_list(extra_cfg);
        group
            .get_or_create_item(b"extra_version")
            .set_value(version.as_bytes());
        group
            .get_or_create_item(b"extra_params")
            .set_value(params.as_bytes());
    }
}

/// `GRFSaveConfig`: save a GRF configuration to the given group name.
#[expect(unsafe_code, reason = "reads the configurations of a live list")]
fn grf_save_config(ini: &mut IniLoadFile, grpname: &[u8], list: *const GRFConfigList) {
    let group = ini.get_or_create_group(grpname);
    group.items.clear();

    for index in 0..list_len(list) {
        // SAFETY: The parent's contract: a live list, which nothing below changes.
        let c = unsafe { &*list_at(list, index) };
        let mut key = format!("{:08X}|", c.ident.grfid.swap_bytes()).into_bytes();
        key.extend_from_slice(&array_as_hex(&c.ident.md5sum));
        key.push(b'|');
        key.extend_from_slice(&c.filename);
        let params = grf_build_param_list(c);
        group.get_or_create_item(&key).set_value(params.as_bytes());
    }
}

/// `IsConversionNeeded`: check whether a conversion should be done, and based on what old
/// setting information.
///
/// To prevent errors when switching back and forth between older and newer version of `OpenTTD`,
/// the type of a setting is never changed. Instead, the setting is renamed, and this function is
/// used to check whether a conversion between the old and new setting is required.
///
/// This checks if the new setting doesn't exist, and if the old does.
///
/// Doing it this way means that if you switch to an older client, the old setting is used, and
/// only on the first time starting a new client, the old setting is converted to the new. After
/// that, they are independent of each other. And you can safely, without errors on either, switch
/// between old and new client.
///
/// `old_var` and `new_var` are the old and the new name of the setting in `group`. Returns the
/// old item to base upgrading on, or none if upgrading should not happen.
fn is_conversion_needed<'a>(
    ini: &'a IniLoadFile,
    group: &[u8],
    old_var: &[u8],
    new_var: &[u8],
) -> Option<&'a IniItem> {
    /* If the group doesn't exist, there is nothing to convert. */
    let igroup = ini.group(group)?;

    /* If the old item doesn't exist, there is nothing to convert. */
    let old_item = igroup.item(old_var)?;

    /* If the new item exists, it means conversion was already done. We only
     * do the conversion the first time, and after that these settings are
     * independent. This allows users to freely change between older and
     * newer clients without breaking anything. */
    igroup.item(new_var).is_none().then_some(old_item)
}

/// The value of an old item. The original reads the value of an item without one, which is
/// undefined; it is empty here.
fn old_value(item: &IniItem) -> &[u8] {
    item.value().unwrap_or_default()
}

/// The conversions of the settings by the version of `openttd.cfg`, which `LoadFromConfig` makes
/// after it has read the settings.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`uint16_t *= CalendarTime::SECONDS_PER_DAY`"
)]
fn convert_old_settings(generic_ini: &IniLoadFile, generic_version: IniFileVersion) {
    let client = settings_client();

    if generic_version < IniFileVersion::IFV_LINKGRAPH_SECONDS {
        let mut linkgraph = settings_newgame().linkgraph.get();
        let seconds = CalendarTime::SECONDS_PER_DAY as u16;
        linkgraph.recalc_interval = linkgraph.recalc_interval.wrapping_mul(seconds);
        linkgraph.recalc_time = linkgraph.recalc_time.wrapping_mul(seconds);
        settings_newgame().linkgraph.set(linkgraph);
    }

    /* Move use_relay_service from generic_ini to private_ini. */
    if generic_version < IniFileVersion::IFV_NETWORK_PRIVATE_SETTINGS {
        let network = generic_ini.group(b"network");
        let use_relay_service = network.and_then(|network| network.item(b"use_relay_service"));
        let value = match use_relay_service.and_then(IniItem::value) {
            Some(b"never") => Some(UseRelayService::URS_NEVER),
            Some(b"ask") => Some(UseRelayService::URS_ASK),
            Some(b"allow") => Some(UseRelayService::URS_ALLOW),
            _ => None,
        };
        if let Some(value) = value {
            client.network.use_relay_service.set(value.to_underlying());
        }
    }

    if generic_version < IniFileVersion::IFV_GAME_TYPE
        && let Some(old_item) = is_conversion_needed(
            generic_ini,
            b"network",
            b"server_advertise",
            b"server_game_type",
        )
    {
        let public = parse_bool(old_value(old_item)).unwrap_or(false);
        client.network.server_game_type.set(if public {
            ServerGameType::SERVER_GAME_TYPE_PUBLIC
        } else {
            ServerGameType::SERVER_GAME_TYPE_LOCAL
        });
    }

    if generic_version < IniFileVersion::IFV_AUTOSAVE_RENAME
        && let Some(old_item) =
            is_conversion_needed(generic_ini, b"gui", b"autosave", b"autosave_interval")
    {
        const OLD_AUTOSAVE_INTERVAL: [&str; 5] =
            ["off", "monthly", "quarterly", "half year", "yearly"];
        let interval = match parse_one_of_many(old_value(old_item), &OLD_AUTOSAVE_INTERVAL) {
            Some(0) => Some(0),
            Some(1) => Some(10),
            Some(2) => Some(30),
            Some(3) => Some(60),
            Some(4) => Some(120),
            _ => None,
        };
        if let Some(interval) = interval {
            client.gui.autosave_interval.set(interval);
        }
    }

    /* Persist the right click close option from older versions. */
    if generic_version < IniFileVersion::IFV_RIGHT_CLICK_CLOSE
        && let Some(old_item) = is_conversion_needed(
            generic_ini,
            b"gui",
            b"right_mouse_wnd_close",
            b"right_click_wnd_close",
        )
    {
        let closes = parse_bool(old_value(old_item)).unwrap_or(false);
        let value = if closes {
            RightClickClose::RCC_YES
        } else {
            RightClickClose::RCC_NO
        };
        client.gui.right_click_wnd_close.set(value.to_underlying());
    }
}

/// `LoadFromConfig`: load the values from the configuration files. `startup` loads the minimal
/// amount of the configuration to "bootstrap" the blitter and such.
pub(crate) fn load_from_config(startup: bool) {
    let generic_ini = config_ini_file(&file_name(&CONFIG_FILE));
    let private_ini = config_ini_file(&file_name(&PRIVATE_FILE));
    let secrets_ini = config_ini_file(&file_name(&SECRETS_FILE));
    let favs_ini = config_ini_file(&file_name(&FAVS_FILE));

    if !startup {
        // Initialize the array of currencies, without preserving the custom one
        crate::currency::reset_currencies(false);
    }

    let generic_version = load_version_from_config(&generic_ini);

    if startup {
        graphics_set_load_config(&generic_ini);
    }

    /* Before the split of private/secrets, we have to look in the generic for these settings. */
    let inis = if generic_version < IniFileVersion::IFV_PRIVATE_SECRETS {
        [&generic_ini, &generic_ini, &generic_ini]
    } else {
        [&generic_ini, &private_ini, &secrets_ini]
    };
    handle_setting_descs(startup, |file, grpname, part| {
        let ini = inis[file as usize];
        match part {
            Part::Table(table, object) => ini_load_settings(ini, table, grpname, object, startup),
            Part::List(list) => ini_load_setting_list(ini, grpname, list),
        }
    });

    /* Load basic settings only during bootstrap, load other settings not during bootstrap */
    if !startup {
        convert_old_settings(&generic_ini, generic_version);

        let mut newgame = grf_load_config(&generic_ini, b"newgrf", false);
        move_grf_config_list(newgrf_config::grfconfig_newgame(), &raw mut newgame);
        let mut statics = grf_load_config(&generic_ini, b"newgrf-static", true);
        move_grf_config_list(newgrf_config::grfconfig_static(), &raw mut statics);
        ai_load_config(&generic_ini, b"ai_players");
        game_load_config(&generic_ini, b"game_scripts");
        (services().picker_load_config)(&raw const favs_ini);
        (services().badge_class_load_config)(&raw const favs_ini);

        load_old_gameopt_settings(&generic_ini);

        validate_settings();
        crate::debug::debug_reconsider_send_remote_messages();

        /* Display scheduled errors */
        for detailed_msg in take_errors() {
            let summary_msg = get_encoded_string(STR_CONFIG_ERROR, &[]);
            (services().schedule_error_message)(summary_msg.span(), detailed_msg.span());
        }
        if !is_window_open(WindowClass::WC_ERRMSG, WindowNumber::from_base(0)) {
            show_first_error();
        }
    }
}

/// `ShowFirstError`.
#[expect(unsafe_code, reason = "the process-lifetime table C++ binds")]
fn show_first_error() {
    // SAFETY: The parent's contract: the session's table names the static world table.
    let world = unsafe { &*((services().session)().world)() };
    (world.show_error)();
}

/// `PrepareOldDiffCustom`, `IniLoadSettings` of `_old_gameopt_settings` and
/// `HandleOldDiffCustom(false)`.
fn load_old_gameopt_settings(generic_ini: &IniLoadFile) {
    crate::saveload::settings_sl::prepare_old_diff_custom();
    let newgame = object_of(settings_newgame());
    ini_load_settings(
        generic_ini,
        OLD_GAMEOPT_SETTINGS,
        b"gameopt",
        newgame,
        false,
    );
    crate::saveload::settings_sl::handle_old_diff_custom(false);
}

/// Remove from `openttd.cfg` what older versions had there.
fn remove_old_entries(generic_ini: &mut IniLoadFile, generic_version: IniFileVersion) {
    if generic_version == IniFileVersion::IFV_0 {
        /* Remove some obsolete groups. These have all been loaded into other groups. */
        generic_ini.remove_group(b"patches");
        generic_ini.remove_group(b"yapf");
        generic_ini.remove_group(b"gameopt");

        /* Remove all settings from the generic ini that are now in the private ini. */
        generic_ini.remove_group(b"server_bind_addresses");
        generic_ini.remove_group(b"servers");
        generic_ini.remove_group(b"bans");
        for table in PRIVATE_SETTING_TABLES {
            remove_entries_from_ini(generic_ini, table);
        }

        /* Remove all settings from the generic ini that are now in the secrets ini. */
        for table in SECRET_SETTING_TABLES {
            remove_entries_from_ini(generic_ini, table);
        }
    }

    if generic_version < IniFileVersion::IFV_REMOVE_GENERATION_SEED
        && let Some(game_creation) = generic_ini.group_mut(b"game_creation")
    {
        game_creation.remove_item(b"generation_seed");
    }

    /* These variables are migrated from generic ini to private ini now. */
    if generic_version < IniFileVersion::IFV_NETWORK_PRIVATE_SETTINGS
        && let Some(network) = generic_ini.group_mut(b"network")
    {
        network.remove_item(b"use_relay_service");
    }
}

/// `SaveToConfig`: save the values to the configuration file.
pub(crate) fn save_to_config() {
    let files = [&CONFIG_FILE, &PRIVATE_FILE, &SECRETS_FILE, &FAVS_FILE].map(file_name);
    let [generic_ini, private_ini, secrets_ini, favs_ini] =
        &mut files.each_ref().map(|file| config_ini_file(file));

    let generic_version = load_version_from_config(generic_ini);

    /* If we newly create the private/secrets file, add a dummy group on top
     * just so we can add a comment before it (that is how IniFile works).
     * This to explain what the file is about. After doing it once, never touch
     * it again, as otherwise we might be reverting user changes. */
    if let Some(group) = private_ini.group_mut(b"private") {
        group.set_comment(
            b"; This file possibly contains private information which can identify you as person.\n",
        );
    }
    if let Some(group) = secrets_ini.group_mut(b"secrets") {
        group.set_comment(
            b"; Do not share this file with others, not even if they claim to be technical support.\n\
              ; This file contains saved passwords and other secrets that should remain private to you!\n",
        );
    }

    remove_old_entries(generic_ini, generic_version);

    let inis = [&mut *generic_ini, &mut *private_ini, &mut *secrets_ini];
    handle_setting_descs(false, |file, grpname, part| {
        let ini = &mut *inis[file as usize];
        match part {
            Part::Table(table, object) => ini_save_settings(ini, table, grpname, object),
            Part::List(list) => ini_save_setting_list(ini, grpname, list),
        }
    });
    graphics_set_save_config(generic_ini);
    grf_save_config(generic_ini, b"newgrf", newgrf_config::grfconfig_newgame());
    grf_save_config(
        generic_ini,
        b"newgrf-static",
        newgrf_config::grfconfig_static(),
    );
    ai_save_config(generic_ini, b"ai_players");
    game_save_config(generic_ini, b"game_scripts");
    (services().picker_save_config)(&raw mut *favs_ini);
    (services().badge_class_save_config)(&raw mut *favs_ini);

    let inis = [generic_ini, private_ini, secrets_ini, favs_ini];
    let inis = inis.map(|ini| {
        save_version_in_config(ini);
        ini
    });
    for (ini, file) in inis.into_iter().zip(&files) {
        save_to_disk(ini, file);
    }
}

/// `GetGRFPresetList`: the list of known `NewGRF` presets, each passed to `append`.
fn get_grf_preset_list(mut append: impl FnMut(&[u8])) {
    let ini = config_ini_file(&file_name(&CONFIG_FILE));
    for group in ini.groups.iter().map(Owned::get) {
        if let Some(name) = group.name.strip_prefix(b"preset-") {
            append(name);
        }
    }
}

/// The name of the group of a preset.
fn preset_section(config_name: &[u8]) -> Vec<u8> {
    [b"preset-", config_name].concat()
}

/// `LoadGRFPresetFromConfig`: load a `NewGRF` configuration by preset-name.
fn load_grf_preset_from_config(config_name: &[u8]) -> GRFConfigList {
    let ini = config_ini_file(&file_name(&CONFIG_FILE));
    grf_load_config(&ini, &preset_section(config_name), false)
}

/// `SaveGRFPresetToConfig`: save a `NewGRF` configuration with a preset name.
fn save_grf_preset_to_config(config_name: &[u8], config: *const GRFConfigList) {
    let config_file = file_name(&CONFIG_FILE);
    let mut ini = config_ini_file(&config_file);
    grf_save_config(&mut ini, &preset_section(config_name), config);
    save_to_disk(&ini, &config_file);
}

/// `DeleteGRFPresetFromConfig`: delete a `NewGRF` configuration by preset name.
fn delete_grf_preset_from_config(config_name: &[u8]) {
    let config_file = file_name(&CONFIG_FILE);
    let mut ini = config_ini_file(&config_file);
    ini.remove_group(&preset_section(config_name));
    save_to_disk(&ini, &config_file);
}

/* Exports for the C++ facades of settings_func.h. */

/// `LoadFromConfig`.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_from_config(startup: u8) {
    load_from_config(startup != 0);
}

/// `SaveToConfig`.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_save_to_config() {
    save_to_config();
}

/// `GetGRFPresetList`: passes `target` and each name to `append`.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_grf_preset_list(
    target: *mut c_void,
    append: extern "C" fn(*mut c_void, ByteSpan),
) {
    get_grf_preset_list(|name| append(target, ByteSpan::of(name)));
}

/// `LoadGRFPresetFromConfig` into `list`, whose configurations are freed.
///
/// # Safety
/// `config_name` denotes live bytes for this call, and `list` is a live list.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_load_grf_preset_from_config(
    config_name: ByteSpan,
    list: *mut GRFConfigList,
) {
    // SAFETY: This function's contract.
    let mut config = load_grf_preset_from_config(unsafe { config_name.bytes() });
    move_grf_config_list(list, &raw mut config);
}

/// `SaveGRFPresetToConfig`.
///
/// # Safety
/// `config_name` denotes live bytes for this call, and `config` is a live list.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_save_grf_preset_to_config(
    config_name: ByteSpan,
    config: *const GRFConfigList,
) {
    // SAFETY: This function's contract.
    save_grf_preset_to_config(unsafe { config_name.bytes() }, config);
}

/// `DeleteGRFPresetFromConfig`.
///
/// # Safety
/// `config_name` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_delete_grf_preset_from_config(config_name: ByteSpan) {
    // SAFETY: This function's contract.
    delete_grf_preset_from_config(unsafe { config_name.bytes() });
}

#[cfg(test)]
mod tests;
