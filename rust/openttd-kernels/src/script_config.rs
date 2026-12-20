/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `script_config.cpp`: the configuration of a script slot, with `ScriptConfigItem`, the
//! info about a single script setting that a script's info record holds.
//!
//! Each configuration is one [`ScriptConfig`] record in its own allocation, owned by one
//! [`Slot`] of `ai_config` or `game_config`: the new-game and current-game settings and
//! each running AI. The native `ScriptConfig`, `AIConfig` and `GameConfig` are views of the
//! record without members of their own, which the native GUI, settings and save code reach
//! through the pointers these slots hand out; the native `ScriptConfigView` begins each
//! view's C++ lifetime in the record's storage as it receives the pointer. A record's address
//! lasts until its slot releases it, as the original's `unique_ptr` target does, and moves with the slot when
//! two slots swap.
//!
//! Every entry runs under the game-state mutex or at startup, and no Rust borrow of a
//! record outlives the entry that takes it. The one callback, a record's
//! `delete_to_load_data`, destroys a native `ScriptInstance::ScriptData` list and reaches
//! no configuration, scanner or script record.

use std::ffi::c_void;
use std::io::Write as _;

use crate::debug::{Bytes, debug};
use crate::industrytype::NativeVec;
use crate::script_info::{Info, ScriptInfoKind};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;

/// `ScriptConfigFlag : uint8_t`: flags for script settings.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptConfigFlag(u8);
impl ScriptConfigFlag {
    /// This value is a boolean (either 0 (false) or 1 (true) ).
    pub const BOOLEAN: Self = Self(1);
    /// This setting can be changed while the Script is running.
    pub const IN_GAME: Self = Self(2);
    /// This setting will only be visible when the Script development tools are active.
    pub const DEVELOPER: Self = Self(3);
}

/// `ScriptConfig::ScriptSettingSource : uint8_t`: where to get the config from, either
/// default (depends on current game mode) or force either newgame or normal.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptSettingSource(u8);
crate::strong_typedef_type::impl_base!(ScriptSettingSource, u8; from_base, #[cfg(test)] base);
impl ScriptSettingSource {
    /// Get the Script config from the current game mode.
    pub const SSS_DEFAULT: Self = Self(0);
    /// Get the newgame Script config.
    pub const SSS_FORCE_NEWGAME: Self = Self(1);
    /// Get the Script config from the current game.
    pub const SSS_FORCE_GAME: Self = Self(2);
}

/// `ScriptConfigFlags`: `EnumBitSet<ScriptConfigFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScriptConfigFlags(u8);
crate::strong_typedef_type::impl_base!(ScriptConfigFlags, u8; #[cfg(test)] from_base);
crate::base_bitset_type::impl_enum_bitset!(ScriptConfigFlags, ScriptConfigFlag, u8; test);
#[cfg(test)]
impl ScriptConfigFlags {
    /// Construct a set containing only `flag`.
    #[must_use]
    pub const fn from_flag(flag: ScriptConfigFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, flag.0))
    }
}

crate::abi::shared_records! {
    fn abi_record;
    /// One entry of `ScriptConfigItem::labels`, the `LabelMapping` from a setting's value to
    /// its text. The labels are kept ordered by value, as the map iterates.
    "OpenTTDScriptConfigLabel" ["script_info"] => pub struct ScriptConfigLabel {
        /// The setting's value.
        pub value: i32,
        /// The text label for the value.
        pub text: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `ScriptConfigItem`: info about a single script setting.
    "OpenTTDScriptConfigItem" ["script_info"] => pub struct ScriptConfigItem {
        /// The name of the configuration setting.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// The description of the configuration setting.
        pub description: NativeVec<u8> => "RustVector<uint8_t>",
        /// The minimal value this configuration setting can have.
        pub min_value: i32,
        /// The maximal value this configuration setting can have.
        pub max_value: i32,
        /// The default value of this configuration setting.
        pub default_value: i32,
        /// The step size in the gui.
        pub step_size: i32,
        /// Flags for the configuration setting.
        pub flags: ScriptConfigFlags,
        /// Text labels for the integer values.
        pub labels: NativeVec<ScriptConfigLabel> => "RustVector<OpenTTDScriptConfigLabel>",
        /// True if all values have a label.
        pub complete_labels: bool,
    }
    /// One entry of `ScriptConfig::settings`, the `std::map<std::string, int>` of a
    /// setting's name to its value. The entries are kept ordered by the name's bytes, with
    /// unique names, as the map iterates.
    "OpenTTDScriptSettingValue" ["script_info"] => pub struct SettingValue {
        /// The name of the setting.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// The value configured for it.
        pub value: i32,
    }
    /// `ScriptConfig`: the script assigned to a slot and the values of its settings.
    "OpenTTDScriptConfig" ["script_info"] => pub struct ScriptConfig {
        /// `AI_INFO` for an `AIConfig`, `GAME_INFO` for a `GameConfig`: whose scanner
        /// `FindInfo` asks.
        pub kind: ScriptInfoKind,
        /// Name of the Script.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Version of the Script.
        pub version: i32,
        /// `ScriptInfo` object for related to this Script version, or null.
        pub info: *mut Info,
        /// List with all setting=>value pairs that are configure for this Script.
        pub settings: NativeVec<SettingValue> => "RustVector<OpenTTDScriptSettingValue>",
        /// Data to load after the Script start: a native `ScriptInstance::ScriptData`, or
        /// null.
        pub to_load_data: *mut OpenTTDScriptData,
        /// `delete` of `to_load_data`, handed over with it.
        pub delete_to_load_data: extern "C" fn(*mut OpenTTDScriptData),
    }
}

impl ScriptConfigItem {
    /// `LabelMapping::find(value)`: the label of `value`, if it has one.
    #[must_use]
    pub fn label(&self, value: i32) -> Option<&ScriptConfigLabel> {
        self.labels
            .binary_search_by_key(&value, |label| label.value)
            .ok()
            .map(|index| &self.labels[index])
    }
    /// `labels[value] = text`: insert the label of `value`, or replace its text.
    pub fn set_label(&mut self, value: i32, text: &[u8]) {
        let text = NativeVec::from_vec(text.to_vec());
        match self
            .labels
            .binary_search_by_key(&value, |label| label.value)
        {
            Ok(index) => self.labels[index].text = text,
            Err(index) => self.labels.insert(index, ScriptConfigLabel { value, text }),
        }
    }
}

/// A native `ScriptInstance::ScriptData` (`script_instance.hpp`), the list of a script's saved
/// data, which Rust holds and hands back without reading; opaque.
#[repr(C)]
#[derive(Debug)]
pub struct OpenTTDScriptData {
    _private: [u8; 0],
}

/// The delete function of a record that has never held load data. The record calls its
/// delete function only for data it holds, so this one is never called.
extern "C" fn no_load_data(_: *mut OpenTTDScriptData) {}

/// How [`reset_slot`] left a slot: the original's branches, which its native caller
/// continues from.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptConfigReset(u8);
crate::strong_typedef_type::impl_base!(ScriptConfigReset, u8; base);
impl ScriptConfigReset {
    /// The slot is empty or has no script; nothing was looked up.
    pub const NO_SCRIPT: Self = Self(0);
    /// The script was found again.
    pub const FOUND: Self = Self(1);
    /// The script was no longer found, and was removed from the slot.
    pub const LOST: Self = Self(2);
}

impl ScriptConfig {
    /// `ScriptConfig()`: an empty configuration of a slot of `kind`.
    pub(crate) const fn new(kind: ScriptInfoKind) -> Self {
        Self {
            kind,
            name: NativeVec::new(),
            version: -1,
            info: std::ptr::null_mut(),
            settings: NativeVec::new(),
            to_load_data: std::ptr::null_mut(),
            delete_to_load_data: no_load_data,
        }
    }

    /// `ScriptConfig(const ScriptConfig &config)`: create a new Script config that is a
    /// copy of an existing config. The copy has no load data.
    pub(crate) fn copy(&self) -> Self {
        let mut config = Self::new(self.kind);
        config.name.clone_from(&self.name);
        config.info = self.info;
        config.version = self.version;
        config.settings = NativeVec::from_vec(
            self.settings
                .iter()
                .map(|item| SettingValue {
                    name: item.name.clone(),
                    value: item.value,
                })
                .collect(),
        );
        config
    }

    /// `to_load_data.reset(data)`: hold `data`, freed by `delete`, then free the data held
    /// before.
    fn reset_load_data(
        &mut self,
        data: *mut OpenTTDScriptData,
        delete: extern "C" fn(*mut OpenTTDScriptData),
    ) {
        let old = std::mem::replace(&mut self.to_load_data, data);
        let old_delete = std::mem::replace(&mut self.delete_to_load_data, delete);
        if !old.is_null() {
            old_delete(old);
        }
    }

    /// `SetToLoadData(nullptr)`: free the data held.
    pub(crate) fn clear_load_data(&mut self) {
        let delete = self.delete_to_load_data;
        self.reset_load_data(std::ptr::null_mut(), delete);
    }

    /// `ClearConfigList`: routine that clears the config list.
    fn clear_config_list(&mut self) {
        self.settings.edit(Vec::clear);
    }

    /// `FindInfo` of the subclass: call back to the Scanner in charge of this Config, to
    /// find the `ScriptInfo` belonging to a name+version.
    fn find_info(&self, name: &[u8], version: i32, force_exact_match: bool) -> *mut Info {
        crate::script_scanner::find_info(self.kind, name, version, force_exact_match)
    }

    /// `Change`: set another Script to be loaded in this slot. `name` is the name of the
    /// Script, `version` the version of the Script to load, or -1 of latest. If
    /// `force_exact_match` try to find the exact same version as specified; if not any
    /// compatible version is ok.
    pub(crate) fn change(&mut self, name: Option<Vec<u8>>, version: i32, force_exact_match: bool) {
        if let Some(name) = name {
            self.name = NativeVec::from_vec(name);
            self.info = self.find_info(&self.name, version, force_exact_match);
        } else {
            self.info = std::ptr::null_mut();
        }
        self.version = if self.info.is_null() {
            -1
        } else {
            self.info_version()
        };
        self.reset_load_data(std::ptr::null_mut(), no_load_data);

        self.clear_config_list();
    }

    /// `info->GetVersion()`.
    #[expect(unsafe_code, reason = "reads the live script record the config links")]
    fn info_version(&self) -> i32 {
        // SAFETY: A non-null `info` is a live record of its scanner. A rescan frees the old
        // records before `ResetConfig` relinks the slots, as the original's `RescanDir` and
        // `Rescan` do; no configuration is read between the two.
        unsafe { (*self.info).version }
    }

    /// `ResetInfo` of `AIConfig` and `GameConfig`: when ever the Scanner is reloaded, all
    /// infos become invalid; this tells the config about it. If `force_exact_match` try to
    /// find the exact same version as specified, if not any version is ok. Returns whether
    /// the reset was successful; false when the script was no longer found.
    pub(crate) fn reset_info(&mut self, force_exact_match: bool) -> bool {
        let version = if force_exact_match { self.version } else { -1 };
        self.info = self.find_info(&self.name, version, force_exact_match);
        !self.info.is_null()
    }

    /// `HasScript`: is this config attached to an Script? In other words, is there a
    /// Script that is assigned to this slot.
    pub(crate) fn has_script(&self) -> bool {
        !self.info.is_null()
    }

    /// `GetConfigList`'s list: the settings of the script, or none without a script.
    #[expect(unsafe_code, reason = "reads the live script record the config links")]
    fn config_list(&self) -> &[ScriptConfigItem] {
        if self.info.is_null() {
            /* A config without a Script has no settings. */
            return &[];
        }
        // SAFETY: As `info_version`; no entry changes the record's list while a config
        // reads it.
        unsafe { (*self.info).config_list.as_slice() }
    }

    /// `AnchorUnchangeableSettings`. As long as the default of a setting has not been
    /// changed, the value of the setting is not stored. This to allow changing the
    /// difficulty setting without having to reset the script's config. However, when a
    /// setting may not be changed in game, we must "anchor" this value to what the setting
    /// would be at the time of starting. Otherwise changing the difficulty setting would
    /// change the setting's value (which isn't allowed).
    #[expect(unsafe_code, reason = "reads the settings of the linked script record")]
    pub(crate) fn anchor_unchangeable_settings(&mut self) {
        let list: *const [ScriptConfigItem] = self.config_list();
        // SAFETY: The list of the linked record, or an empty one; `get_setting` and
        // `set_setting` change only this config's values, and the record outlives the
        // entry.
        for item in unsafe { &*list } {
            if !item.flags.test(ScriptConfigFlag::IN_GAME) {
                let value = self.get_setting(&item.name);
                self.set_setting(&item.name, value);
            }
        }
    }

    /// `GetSetting`: the value of a setting for this config. It might fallback to its
    /// 'info' to find the default value (if not set or if not-custom difficulty level).
    /// Returns the (default) value of the setting, or -1 if the setting was not found.
    #[expect(unsafe_code, reason = "reads the live script record the config links")]
    pub(crate) fn get_setting(&self, name: &[u8]) -> i32 {
        if let Ok(index) = self
            .settings
            .binary_search_by(|item| item.name.as_slice().cmp(name))
        {
            return self.settings[index].value;
        }
        // The original reads `info` without a check: a config's caller reads a setting only
        // while a script is linked.
        // SAFETY: As `info_version`.
        unsafe { (*self.info).get_setting_default_value(name) }
    }

    /// `SetSetting`: set the value of a setting for this config.
    #[expect(unsafe_code, reason = "reads the live script record the config links")]
    pub(crate) fn set_setting(&mut self, name: &[u8], value: i32) {
        /* You can only set Script specific settings if an Script is selected. */
        if self.info.is_null() {
            return;
        }

        // SAFETY: As `info_version`.
        let config_item = unsafe { (*self.info).get_config_item(name) };
        if config_item.is_null() {
            return;
        }

        // SAFETY: An item of the live record, read once.
        let (min_value, max_value) =
            unsafe { ((*config_item).min_value, (*config_item).max_value) };
        let value = crate::math::clamp(value, min_value, max_value);

        match self
            .settings
            .binary_search_by(|item| item.name.as_slice().cmp(name))
        {
            Ok(index) => self.settings[index].value = value,
            Err(index) => self.settings.insert(
                index,
                SettingValue {
                    name: NativeVec::from_vec(name.to_vec()),
                    value,
                },
            ),
        }
    }

    /// `ResetSettings`: reset all settings to their default value.
    fn reset_settings(&mut self) {
        self.settings.edit(Vec::clear);
    }

    /// `ResetEditableSettings`: reset only editable and visible settings to their default
    /// value.
    #[expect(unsafe_code, reason = "reads the live script record the config links")]
    pub(crate) fn reset_editable_settings(
        &mut self,
        s: &crate::services::Services,
        yet_to_start: bool,
    ) {
        if self.info.is_null() {
            return self.reset_settings();
        }

        let mut index = 0;
        while index < self.settings.len() {
            // SAFETY: As `info_version`.
            let config_item = unsafe { (*self.info).get_config_item(&self.settings[index].name) };
            native_assert!(!config_item.is_null());

            // Each flag read is on the right of its `||`, as in the original: with assertions
            // off, a setting the rescanned script dropped is reset when neither is reached.
            // SAFETY: An item of the live record, read only when `yet_to_start` is false.
            let editable =
                yet_to_start || unsafe { (*config_item).flags }.test(ScriptConfigFlag::IN_GAME);
            // SAFETY: As above, read only when `ai_developer_tools` is off.
            let visible = s.settings().ai_developer_tools()
                || !unsafe { (*config_item).flags }.test(ScriptConfigFlag::DEVELOPER);

            if editable && visible {
                self.settings.edit(|settings| settings.remove(index));
            } else {
                index += 1;
            }
        }
    }

    /// `StringToSettings`: convert a string which is stored in the config file or
    /// savegames to custom settings of this Script.
    pub(crate) fn string_to_settings(&mut self, value: &[u8]) {
        let mut to_process = value;
        loop {
            /* Analyze the string ('name=value,name=value\0') */
            let Some(pos) = to_process.iter().position(|&byte| byte == b'=') else {
                return;
            };

            let item_name = &to_process[..pos];

            to_process = &to_process[pos + 1..];
            let pos = to_process.iter().position(|&byte| byte == b',');
            // `std::from_chars` of an `int`: the value stays 0 when the text before the
            // comma does not start with a number in range.
            let digits = &to_process[..pos.unwrap_or(to_process.len())];
            let parsed = crate::integer::parse(digits, 10, 32, true, false);
            // The parse masks a signed 32-bit result to its low 32 bits.
            let [b0, b1, b2, b3, ..] = parsed.value_bits.to_le_bytes();
            let item_value = if parsed.length == 0 {
                0
            } else {
                i32::from_le_bytes([b0, b1, b2, b3])
            };

            self.set_setting(item_name, item_value);

            let Some(pos) = pos else {
                return;
            };
            to_process = &to_process[pos + 1..];
        }
    }

    /// `SettingsToString`: convert the custom settings to a string that can be stored in
    /// the config file or savegames.
    pub(crate) fn settings_to_string(&self, mut append: impl FnMut(&[u8])) {
        // The original appends `name=value,` for each setting and then removes the last
        // ','; here each comma after the first setting is written before it.
        for (index, item) in self.settings.iter().enumerate() {
            if index > 0 {
                append(b",");
            }
            append(&item.name);
            append(b"=");
            // An `i32` in decimal is at most 11 bytes.
            let mut digits = [0_u8; 11];
            let mut free = &mut digits[..];
            // Every `i32` fits, so the write cannot fail.
            let _ = write!(free, "{}", item.value);
            let length = 11 - free.len();
            append(&digits[..length]);
        }
    }
}

impl Drop for ScriptConfig {
    /// `~ScriptConfig`: delete an Script configuration.
    fn drop(&mut self) {
        self.reset_settings();
        self.reset_load_data(std::ptr::null_mut(), no_load_data);
    }
}

/// One owning slot of a configuration: a `std::unique_ptr<AIConfig>` or
/// `std::unique_ptr<GameConfig>`, null when empty. The record's address is the native
/// pointer the slot hands out.
pub(crate) struct Slot(*mut ScriptConfig);
impl Slot {
    /// An empty slot.
    pub(crate) const EMPTY: Self = Self(std::ptr::null_mut());

    /// The record, or null.
    pub(crate) const fn get(&self) -> *mut ScriptConfig {
        self.0
    }

    /// `if (config == nullptr) config = std::make_unique<...>()`: the record, created empty
    /// for `kind` when the slot has none.
    pub(crate) fn get_or_create(&mut self, kind: ScriptInfoKind) -> *mut ScriptConfig {
        if self.0.is_null() {
            self.0 = Box::into_raw(Box::new(ScriptConfig::new(kind)));
        }
        self.0
    }

    /// `slot = std::make_unique<...>(config)`: hold `config`, then destroy the record held
    /// before.
    pub(crate) fn set(&mut self, config: ScriptConfig) -> *mut ScriptConfig {
        let old = std::mem::replace(&mut self.0, Box::into_raw(Box::new(config)));
        Self::destroy(old);
        self.0
    }

    /// `slot.reset()`: empty the slot, then destroy its record.
    pub(crate) fn reset(&mut self) {
        let old = std::mem::replace(&mut self.0, std::ptr::null_mut());
        Self::destroy(old);
    }

    /// The destruction of a record a slot no longer holds.
    #[expect(unsafe_code, reason = "frees a slot's own allocation")]
    fn destroy(config: *mut ScriptConfig) {
        if !config.is_null() {
            // SAFETY: Every non-null slot value is a `Box` allocation that only this slot
            // held; the native pointers to it end with the slot's ownership, as the
            // `unique_ptr` target's do.
            drop(unsafe { Box::from_raw(config) });
        }
    }

    /// The copy of `ScriptConfigSettings::operator=`: a null source slot leaves the target
    /// as it is.
    #[expect(unsafe_code, reason = "reads a slot's live record")]
    pub(crate) fn copy_from(&mut self, other: &Self) {
        if !other.0.is_null() {
            // SAFETY: A non-null slot holds a live record; the borrow ends with the copy.
            let copy = unsafe { (*other.0).copy() };
            self.set(copy);
        }
    }
}

/// The settings-slot part of `AI::ResetConfig` and `Game::ResetConfig`: check whether the
/// configuration can reload its script inside the slot. If not, remove the script from the
/// slot (which, for an AI, will assign a random new AI on reload). `force_exact_match` is
/// set for the current game and not for the new game. Returns how the slot was left and,
/// when the script was found, the info it is linked to now (`GetInfo()`), else null.
#[expect(unsafe_code, reason = "changes a slot's live record")]
pub(crate) fn reset_slot(slot: &Slot, force_exact_match: bool) -> (ScriptConfigReset, *mut Info) {
    let config = slot.get();
    // SAFETY: A non-null slot holds a live record, which nothing else borrows during the
    // entry.
    let Some(config) = (unsafe { config.as_mut() }) else {
        return (ScriptConfigReset::NO_SCRIPT, std::ptr::null_mut());
    };
    if !config.has_script() {
        return (ScriptConfigReset::NO_SCRIPT, std::ptr::null_mut());
    }
    if config.reset_info(force_exact_match) {
        return (ScriptConfigReset::FOUND, config.info);
    }
    if config.kind == ScriptInfoKind::GAME_INFO {
        debug!(
            script,
            0,
            "After a reload, the GameScript by the name '{}' was no longer found, and removed from the list.",
            Bytes(&config.name)
        );
    } else {
        debug!(
            script,
            0,
            "After a reload, the AI by the name '{}' was no longer found, and removed from the list.",
            Bytes(&config.name)
        );
    }
    config.change(None, -1, false);
    (ScriptConfigReset::LOST, std::ptr::null_mut())
}

/// [`ScriptConfig::change`] for `ScriptConfig::Change`; without `has_name` the name is
/// `std::nullopt`.
///
/// # Safety
/// `config` is a live record a slot holds, and `name` is readable for the call.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_change(
    config: *mut ScriptConfig,
    name: ByteSpan,
    has_name: bool,
    version: i32,
    force_exact_match: bool,
) {
    // The name is copied before the record is borrowed: a caller may pass a view of the
    // record's own name.
    // SAFETY: The caller's contract.
    let name = has_name.then(|| unsafe { name.bytes() }.to_vec());
    // SAFETY: The caller's contract; the borrow ends with the call.
    unsafe { (*config).change(name, version, force_exact_match) };
}

/// [`ScriptConfig::reset_info`] for `AIConfig::ResetInfo` and `GameConfig::ResetInfo`.
///
/// # Safety
/// `config` is a live record a slot holds.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_reset_info(
    config: *mut ScriptConfig,
    force_exact_match: bool,
) -> u8 {
    // SAFETY: The caller's contract; the borrow ends with the call.
    u8::from(unsafe { (*config).reset_info(force_exact_match) })
}

/// [`ScriptConfig::anchor_unchangeable_settings`] for `AnchorUnchangeableSettings`.
///
/// # Safety
/// As [`openttd_rust_script_config_reset_info`].
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_anchor_unchangeable_settings(
    config: *mut ScriptConfig,
) {
    // SAFETY: The caller's contract; the borrow ends with the call.
    unsafe { (*config).anchor_unchangeable_settings() };
}

/// [`ScriptConfig::get_setting`] for `GetSetting`.
///
/// # Safety
/// `config` is a live record a slot holds, and `name` is readable for the call.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_get_setting(
    config: *const ScriptConfig,
    name: ByteSpan,
) -> i32 {
    // SAFETY: The caller's contract; the borrows end with the call.
    unsafe { (*config).get_setting(name.bytes()) }
}

/// [`ScriptConfig::set_setting`] for `SetSetting`.
///
/// # Safety
/// `config` is a live record a slot holds, and `name` is readable for the call and no
/// view of the record's settings.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_set_setting(
    config: *mut ScriptConfig,
    name: ByteSpan,
    value: i32,
) {
    // SAFETY: The caller's contract; the borrows end with the call.
    unsafe { (*config).set_setting(name.bytes(), value) };
}

/// [`ScriptConfig::reset_editable_settings`] for `ResetEditableSettings`.
///
/// # Safety
/// As [`openttd_rust_script_config_reset_info`].
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_reset_editable_settings(
    config: *mut ScriptConfig,
    s: &crate::services::Services,
    yet_to_start: bool,
) {
    // SAFETY: The caller's contract; the borrow ends with the call.
    unsafe { (*config).reset_editable_settings(s, yet_to_start) };
}

/// [`ScriptConfig::string_to_settings`] for `StringToSettings`.
///
/// # Safety
/// `config` is a live record a slot holds, and `value` is readable for the call and no
/// view of the record.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_string_to_settings(
    config: *mut ScriptConfig,
    value: ByteSpan,
) {
    // SAFETY: The caller's contract; the borrows end with the call.
    unsafe { (*config).string_to_settings(value.bytes()) };
}

/// [`ScriptConfig::settings_to_string`] for `SettingsToString`, appended to the caller's
/// empty `std::string`.
///
/// # Safety
/// `config` is a live record a slot holds, and `output` the caller's live `std::string`.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_settings_to_string(
    config: *const ScriptConfig,
    output: *mut c_void,
) {
    // SAFETY: The caller's contract; the borrow ends with the call.
    let config = unsafe { &*config };
    config.settings_to_string(|bytes| {
        // SAFETY: The caller's contract: `output` is its string, which is not part of the
        // record.
        unsafe { crate::string_services::append(output, bytes) };
    });
}

/// `SetToLoadData`: hold `data`, which `delete` frees, and free the data held before.
///
/// # Safety
/// `config` is a live record a slot holds, and `data` a native `ScriptData` that only
/// `delete` frees, or null.
#[expect(unsafe_code, reason = "the exported symbol and the slot's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_config_set_to_load_data(
    config: *mut ScriptConfig,
    data: *mut OpenTTDScriptData,
    delete: extern "C" fn(*mut OpenTTDScriptData),
) {
    // SAFETY: The caller's contract; the callback reaches no configuration.
    unsafe { (*config).reset_load_data(data, delete) };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::script_info::{
        ScriptInfo, openttd_rust_script_info_free, openttd_rust_script_info_new,
    };
    use crate::script_scanner::{
        ListEntry, Registry, openttd_rust_script_scanner_free, openttd_rust_script_scanner_new,
    };
    use std::cell::RefCell;
    use std::sync::MutexGuard;

    /// Hold the process-wide registries, slots and session state for one test: the lock
    /// every test that writes the session's game mode takes.
    pub(crate) fn statics() -> MutexGuard<'static, ()> {
        crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A shell address nothing dereferences.
    fn shell(n: usize) -> *mut ScriptInfo {
        std::ptr::without_provenance_mut(n * 16)
    }

    /// A setting of a script's info, as `AddSetting` completes it.
    fn item(
        name: &[u8],
        min_value: i32,
        max_value: i32,
        default_value: i32,
        flags: u8,
    ) -> ScriptConfigItem {
        ScriptConfigItem {
            name: NativeVec::from_vec(name.to_vec()),
            description: NativeVec::new(),
            min_value,
            max_value,
            default_value,
            step_size: 1,
            flags: ScriptConfigFlags::from_base(flags),
            labels: NativeVec::new(),
            complete_labels: false,
        }
    }

    /// A script record of `kind` with `name`, `version` and `settings`, which the test frees.
    #[expect(unsafe_code, reason = "fills the record it just allocated")]
    pub(crate) fn info(
        n: usize,
        kind: ScriptInfoKind,
        name: &[u8],
        version: i32,
        settings: Vec<ScriptConfigItem>,
    ) -> *mut Info {
        let info = openttd_rust_script_info_new(shell(n), kind.base());
        // SAFETY: The record was just allocated and nothing else reaches it.
        let record = unsafe { &mut *info };
        record.name = NativeVec::from_vec(name.to_vec());
        record.version = version;
        record.config_list = NativeVec::from_vec(settings);
        info
    }

    /// The `Settings` script of `tools/script-discovery-ai`: a ranged setting, a medium-valued
    /// one, a boolean flag and one with a long name.
    pub(crate) fn settings_script(
        n: usize,
        kind: ScriptInfoKind,
        name: &[u8],
        version: i32,
    ) -> *mut Info {
        info(
            n,
            kind,
            name,
            version,
            vec![
                item(b"ranged", -5, 5, 1, 0),
                item(b"medium", 0, 20, 7, 0),
                item(b"flag", 0, 1, 1, 1 << 1),
                item(b"a_b_c", -100, 1_000_000, 3, 0),
                item(b"ranged", 0, 1, 0, 0),
            ],
        )
    }

    /// The registry of `kind`'s scanner, holding `scripts` in both lists as a scan leaves
    /// them: the list of all scripts under `name.version` and the unique list under the name
    /// of the highest version.
    #[expect(unsafe_code, reason = "builds the registry it passes to the static")]
    pub(crate) fn registry(kind: ScriptInfoKind, scripts: &[*mut Info]) -> *mut Registry {
        let registry = openttd_rust_script_scanner_new(kind.base());
        let mut all = Vec::new();
        let mut unique: Vec<ListEntry> = Vec::new();
        for &script in scripts {
            // SAFETY: The test's live records.
            let (name, version) = unsafe { ((*script).name.to_vec(), (*script).version) };
            all.push(ListEntry {
                name: NativeVec::from_vec(crate::script_scanner::with_version(&name, version)),
                info: script,
            });
            match unique
                .iter_mut()
                .find(|entry| entry.name.as_slice() == name)
            {
                // SAFETY: As above.
                Some(entry) if unsafe { (*entry.info).version } < version => entry.info = script,
                Some(_) => {}
                None => unique.push(ListEntry {
                    name: NativeVec::from_vec(name),
                    info: script,
                }),
            }
        }
        all.sort_by(|a, b| a.name.as_slice().cmp(b.name.as_slice()));
        unique.sort_by(|a, b| a.name.as_slice().cmp(b.name.as_slice()));
        // SAFETY: The registry was just allocated and nothing else reaches it.
        let record = unsafe { &mut *registry };
        record.info_list = NativeVec::from_vec(all);
        record.info_single_list = NativeVec::from_vec(unique);
        registry
    }

    /// Free a test registry and the records it lists.
    #[expect(unsafe_code, reason = "frees the test's registry and records")]
    pub(crate) fn free(registry: *mut Registry, scripts: &[*mut Info]) {
        // SAFETY: The test's registry and records, freed once.
        unsafe {
            openttd_rust_script_scanner_free(registry);
            for &script in scripts {
                openttd_rust_script_info_free(script);
            }
        }
    }

    /// Free a test record no registry lists.
    #[expect(unsafe_code, reason = "frees the test's record")]
    pub(crate) fn free_info_record(script: *mut Info) {
        // SAFETY: The test's record, freed once.
        unsafe { openttd_rust_script_info_free(script) };
    }

    /// The configuration's settings as `(name, value)` pairs.
    fn values(config: &ScriptConfig) -> Vec<(Vec<u8>, i32)> {
        config
            .settings
            .iter()
            .map(|item| (item.name.to_vec(), item.value))
            .collect()
    }

    /// `SettingsToString` collected into bytes.
    fn settings_string(config: &ScriptConfig) -> Vec<u8> {
        let mut result = Vec::new();
        config.settings_to_string(|bytes| result.extend_from_slice(bytes));
        result
    }

    thread_local! {
        /// The load data the recording delete function freed, in order.
        static FREED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    }
    extern "C" fn record_delete(data: *mut OpenTTDScriptData) {
        FREED.with(|f| f.borrow_mut().push(data.addr()));
    }

    /// `StringToSettings` and `SettingsToString` over the `Settings` script: the last pair of
    /// a name wins, values clamp to the first setting of their name, trailing bytes after the
    /// digits are ignored, text with no digits or out of `int` range gives 0, an unknown name
    /// is dropped and a last pair without `=` ends the parse. The string is in name order.
    #[test]
    fn string_to_settings_follows_from_chars_and_the_map() {
        let script = settings_script(1, ScriptInfoKind::AI_INFO, b"Settings", 1);
        let mut config = ScriptConfig::new(ScriptInfoKind::AI_INFO);
        config.info = script;
        config.string_to_settings(
            b"ranged=9,medium=12x,flag=,a_b_c=99999999999,nosuch=3,ranged=-9,tail",
        );
        assert_eq!(
            values(&config),
            [
                (b"a_b_c".to_vec(), 0),
                (b"flag".to_vec(), 0),
                (b"medium".to_vec(), 12),
                (b"ranged".to_vec(), -5),
            ]
        );
        assert_eq!(
            settings_string(&config),
            b"a_b_c=0,flag=0,medium=12,ranged=-5"
        );
        config.string_to_settings(b"medium=-3,a_b_c=-2147483648");
        assert_eq!(config.get_setting(b"medium"), 0, "clamped to the minimum");
        assert_eq!(config.get_setting(b"a_b_c"), -100);
        config.string_to_settings(b"medium=19");
        assert_eq!(
            config.get_setting(b"medium"),
            19,
            "a last pair without a comma applies"
        );

        let mut defaults = ScriptConfig::new(ScriptInfoKind::AI_INFO);
        defaults.info = script;
        assert_eq!(settings_string(&defaults), b"");
        assert_eq!(
            defaults.get_setting(b"ranged"),
            1,
            "the first item's default"
        );
        assert_eq!(defaults.get_setting(b"nosuch"), -1);
        defaults.anchor_unchangeable_settings();
        assert_eq!(
            values(&defaults),
            [
                (b"a_b_c".to_vec(), 3),
                (b"flag".to_vec(), 1),
                (b"medium".to_vec(), 7),
                (b"ranged".to_vec(), 1),
            ],
            "no setting is in-game, so each is anchored at its default"
        );

        let mut empty = ScriptConfig::new(ScriptInfoKind::AI_INFO);
        empty.string_to_settings(b"ranged=2");
        assert!(empty.settings.is_empty(), "no settings without a script");
        drop((config, defaults, empty));
        free_info_record(script);
    }

    /// Test 1: `ResetEditableSettings` removes a value when the setting is editable (the
    /// script is yet to start, or the setting is in-game) and visible (the developer tools
    /// are on, or the setting is not a developer one); without a script it removes all.
    #[test]
    fn reset_editable_settings_over_every_combination() {
        const IN_GAME: u8 = 1 << 2;
        const DEVELOPER: u8 = 1 << 3;
        let flags = [0, IN_GAME, DEVELOPER, IN_GAME | DEVELOPER];
        let names: [&[u8]; 4] = [b"plain", b"ingame", b"developer", b"both"];
        let script = info(
            2,
            ScriptInfoKind::GAME_INFO,
            b"Edit",
            1,
            names
                .iter()
                .zip(flags)
                .map(|(name, flags)| item(name, 0, 10, 0, flags))
                .collect(),
        );
        for developer_tools in [false, true] {
            let tools: &'static bool = Box::leak(Box::new(developer_tools));
            let s = crate::services::Services {
                settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                    ai_developer_tools: tools,
                    ..crate::settings_type::SettingAddresses::NULL
                })),
                ..crate::test_tables::SHARED
            };
            for yet_to_start in [false, true] {
                let mut config = ScriptConfig::new(ScriptInfoKind::GAME_INFO);
                config.info = script;
                for name in names {
                    config.set_setting(name, 5);
                }
                config.reset_editable_settings(&s, yet_to_start);
                let kept: Vec<Vec<u8>> = config
                    .settings
                    .iter()
                    .map(|item| item.name.to_vec())
                    .collect();
                let mut expected: Vec<Vec<u8>> = names
                    .iter()
                    .zip(flags)
                    .filter(|&(_, flags)| {
                        let editable = yet_to_start || flags & IN_GAME != 0;
                        let visible = developer_tools || flags & DEVELOPER == 0;
                        !(editable && visible)
                    })
                    .map(|(name, _)| name.to_vec())
                    .collect();
                expected.sort();
                assert_eq!(
                    kept, expected,
                    "yet_to_start {yet_to_start}, tools {developer_tools}"
                );

                config.info = std::ptr::null_mut();
                config.settings.push(SettingValue {
                    name: NativeVec::from_vec(b"plain".to_vec()),
                    value: 5,
                });
                config.reset_editable_settings(&s, yet_to_start);
                assert!(
                    config.settings.is_empty(),
                    "a config without a script resets all"
                );
            }
        }
        free_info_record(script);
    }

    /// Test 1, continued: a rescan found a newer version that dropped a stored setting, so
    /// its item is null. With assertions off, `yet_to_start` and the developer tools spare
    /// both flag reads, and the original erases the setting with the others.
    #[test]
    fn reset_editable_settings_erases_a_dropped_setting_without_assertions() {
        extern "C" fn not_reached(_: *const u8, _: usize, _: u32) {
            std::process::abort();
        }
        if crate::services_assert::isolate_test_record(
            "script_config::tests::reset_editable_settings_erases_a_dropped_setting_without_assertions",
        ) {
            return;
        }
        crate::services_assert::bind_test_table(not_reached, false);
        let script = info(
            6,
            ScriptInfoKind::AI_INFO,
            b"Dropped",
            2,
            vec![item(b"kept", 0, 10, 0, 0)],
        );
        let s = crate::services::Services {
            settings: Box::leak(Box::new(crate::settings_type::SettingAddresses {
                ai_developer_tools: &true,
                ..crate::settings_type::SettingAddresses::NULL
            })),
            ..crate::test_tables::SHARED
        };
        let mut config = ScriptConfig::new(ScriptInfoKind::AI_INFO);
        config.info = script;
        config.set_setting(b"kept", 5);
        config.settings.edit(|settings| {
            settings.insert(
                0,
                SettingValue {
                    name: NativeVec::from_vec(b"gone".to_vec()),
                    value: 5,
                },
            );
        });
        config.reset_editable_settings(&s, true);
        assert!(config.settings.is_empty());
        free_info_record(script);
    }

    /// Test 2: a settings slot's reset after a rescan. A found script stays, forced to its
    /// exact version or not; a lost one prints its kind's text, loses its info, settings and
    /// version and keeps its name. An empty or scriptless slot is not looked up.
    #[test]
    #[expect(unsafe_code, reason = "reads the slots' live records")]
    fn reset_slot_finds_or_removes_the_script() {
        let _statics = statics();
        let old = settings_script(3, ScriptInfoKind::AI_INFO, b"Here", 1);
        let new = settings_script(4, ScriptInfoKind::AI_INFO, b"Here", 2);
        let ai = registry(ScriptInfoKind::AI_INFO, &[old, new]);
        let story = settings_script(5, ScriptInfoKind::GAME_INFO, b"Story", 1);
        let game = registry(ScriptInfoKind::GAME_INFO, &[story]);
        crate::debug::tests::take();

        assert_eq!(
            reset_slot(&Slot::EMPTY, true).0,
            ScriptConfigReset::NO_SCRIPT
        );
        let mut slot = Slot::EMPTY;
        slot.get_or_create(ScriptInfoKind::AI_INFO);
        assert_eq!(reset_slot(&slot, true).0, ScriptConfigReset::NO_SCRIPT);

        // SAFETY: The slot's live record; each borrow ends before the next entry.
        let config = || unsafe { &mut *slot.get() };
        config().change(Some(b"Here".to_vec()), 1, true);
        config().set_setting(b"medium", 9);
        assert_eq!(config().info, old);
        assert_eq!(reset_slot(&slot, true).0, ScriptConfigReset::FOUND);
        assert_eq!(config().info, old, "forced: the exact version");
        assert_eq!(reset_slot(&slot, false).0, ScriptConfigReset::FOUND);
        assert_eq!(config().info, new, "not forced: the latest version");
        assert_eq!(config().version, 1, "ResetInfo keeps the version");
        assert_eq!(values(config()), [(b"medium".to_vec(), 9)]);

        let gone = settings_script(6, ScriptInfoKind::AI_INFO, b"Gone", 3);
        config().name = NativeVec::from_vec(b"Gone".to_vec());
        config().info = gone;
        config().version = 3;
        assert_eq!(reset_slot(&slot, true).0, ScriptConfigReset::LOST);
        assert!(config().info.is_null());
        assert_eq!(config().version, -1);
        assert!(config().settings.is_empty());
        assert_eq!(config().name.as_slice(), b"Gone");

        let mut game_slot = Slot::EMPTY;
        game_slot.set(ScriptConfig::new(ScriptInfoKind::GAME_INFO));
        // SAFETY: As above.
        let game_config = unsafe { &mut *game_slot.get() };
        game_config.change(Some(b"Story".to_vec()), -1, false);
        assert_eq!(game_config.info, story);
        game_config.name = NativeVec::from_vec(b"Lost".to_vec());
        assert_eq!(reset_slot(&game_slot, false).0, ScriptConfigReset::LOST);
        let script = |text: &str| ("script".to_owned(), 0, text.as_bytes().to_vec());
        assert_eq!(
            crate::debug::tests::take(),
            [
                script(
                    "After a reload, the AI by the name 'Gone' was no longer found, and removed from the list."
                ),
                script(
                    "After a reload, the GameScript by the name 'Lost' was no longer found, and removed from the list."
                ),
            ]
        );

        slot.reset();
        game_slot.reset();
        free(ai, &[old, new, gone]);
        free(game, &[story]);
    }

    /// Test 3: load data is freed once, by the function handed over with it: by `Change`, by
    /// a replacing set and by the record's release; a copy takes none.
    #[test]
    fn load_data_is_freed_exactly_once() {
        FREED.with(|f| f.borrow_mut().clear());
        let data = |n: usize| std::ptr::without_provenance_mut::<OpenTTDScriptData>(n * 8);
        let mut config = ScriptConfig::new(ScriptInfoKind::AI_INFO);
        config.reset_load_data(data(1), record_delete);
        config.reset_load_data(data(2), record_delete);
        assert_eq!(FREED.with(|f| f.borrow().clone()), [8], "a replacing set");
        let copy = config.copy();
        assert!(copy.to_load_data.is_null());
        drop(copy);
        config.change(None, -1, false);
        assert_eq!(
            FREED.with(|f| f.borrow().clone()),
            [8, 16],
            "the copy freed nothing; change did"
        );
        config.reset_load_data(data(3), record_delete);
        config.reset_load_data(std::ptr::null_mut(), no_load_data);
        config.reset_load_data(data(4), record_delete);
        drop(config);
        assert_eq!(
            FREED.with(|f| f.borrow().clone()),
            [8, 16, 24, 32],
            "set to null, then the release"
        );
    }
}
