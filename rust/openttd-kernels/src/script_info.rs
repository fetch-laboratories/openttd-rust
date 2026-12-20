/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `script_info.cpp`: all static information of a script, like author, name and version,
//! with the settings it defines.
//!
//! Each native `ScriptInfo` shell (`AIInfo`, `GameInfo`, `AILibrary`, `GameLibrary`) holds
//! one [`Info`] record from its construction to its destruction, and nothing else frees a
//! record. The shell's native constructor frames run the Squirrel VM and write the record's
//! fields in place; the native GUI and configuration read them in place. Every access is
//! serialized by the game-state mutex or runs during a scan, which holds it, and no Rust
//! borrow of a record outlives the entry that takes it: a VM call can run between two
//! entries and reach the same record.

use crate::industrytype::NativeVec;
use crate::script_config::{ScriptConfigFlag, ScriptConfigFlags, ScriptConfigItem};
use crate::services::ByteSpan;

/// Opaque native `ScriptInfo`, the shell of a record.
#[repr(C)]
pub struct ScriptInfo {
    _private: [u8; 0],
}

/// Which of `ScriptInfo`'s subclasses a record belongs to, and so which scanner registers it.
/// The original casts or calls a virtual where Rust matches on this.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptInfoKind(u8);
crate::strong_typedef_type::impl_base!(ScriptInfoKind, u8);
impl ScriptInfoKind {
    /// `AIInfo`, found by `AIScannerInfo`.
    pub const AI_INFO: Self = Self(0);
    /// `GameInfo`, found by `GameScannerInfo`.
    pub const GAME_INFO: Self = Self(1);
    /// `AILibrary`, found by `AIScannerLibrary`.
    pub const AI_LIBRARY: Self = Self(2);
    /// `GameLibrary`, found by `GameScannerLibrary`.
    pub const GAME_LIBRARY: Self = Self(3);
}

crate::abi::shared_records! {
    fn abi_record;
    /// All static information from a script like name, version, etc.: the members of
    /// `ScriptInfo` and of its four subclasses.
    "OpenTTDScriptInfo" ["script_info"] => pub struct Info {
        /// The native object that holds this record.
        pub shell: *mut ScriptInfo => class,
        /// The subclass of the shell.
        pub kind: ScriptInfoKind,
        /// The full path of the script.
        pub main_script: NativeVec<u8> => "RustVector<uint8_t>",
        /// If, which tar file the script was in.
        pub tar_file: NativeVec<u8> => "RustVector<uint8_t>",
        /// Author of the script.
        pub author: NativeVec<u8> => "RustVector<uint8_t>",
        /// Full name of the script.
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Short name (4 chars) which uniquely identifies the script.
        pub short_name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Small description of the script.
        pub description: NativeVec<u8> => "RustVector<uint8_t>",
        /// The date the script was written at.
        pub date: NativeVec<u8> => "RustVector<uint8_t>",
        /// Name of the main class in the script.
        pub instance_name: NativeVec<u8> => "RustVector<uint8_t>",
        /// Version of the script.
        pub version: i32,
        /// URL of the script.
        pub url: NativeVec<u8> => "RustVector<uint8_t>",
        /// List of settings from this Script.
        pub config_list: NativeVec<ScriptConfigItem> => "RustVector<OpenTTDScriptConfigItem>",
        /// `AIInfo`, `GameInfo`: the script can load savegame data if the version is equal
        /// or greater than this.
        pub min_loadable_version: i32,
        /// `AIInfo`: should this AI be used when the user wants a "random AI"?
        pub use_as_random: bool,
        /// `GameInfo`: is the script selectable by non-developers?
        pub is_developer_only: bool,
        /// `AIInfo`, `GameInfo`: API version used by this script.
        pub api_version: NativeVec<u8> => "RustVector<uint8_t>",
        /// `AILibrary`, `GameLibrary`: the category this library is in.
        pub category: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// The integers of a setting `ScriptInfo::AddSetting`'s native table walk read: the
    /// fields of its local `ScriptConfigItem`, the `medium_value` and the set of properties
    /// present. The name and description cross beside it.
    #[derive(Clone, Copy)]
    "OpenTTDScriptSettingProperties" ["script_info"] => pub struct SettingProperties {
        pub min_value: i32,
        pub max_value: i32,
        pub default_value: i32,
        pub step_size: i32,
        pub flags: ScriptConfigFlags,
        pub medium_value: i32,
        pub present: ScriptConfigItemKeys,
    }
}

/// `ScriptConfigItemKey : uint8_t` (`script_info.cpp`): the properties of a setting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptConfigItemKey(u8);
impl ScriptConfigItemKey {
    pub const NAME: Self = Self(0);
    pub const DESCRIPTION: Self = Self(1);
    pub const MIN_VALUE: Self = Self(2);
    pub const MAX_VALUE: Self = Self(3);
    pub const MEDIUM_VALUE: Self = Self(4);
    pub const DEFAULT_VALUE: Self = Self(5);
    pub const FLAGS: Self = Self(6);
}

/// `ScriptConfigItemKeys`: `EnumBitSet<ScriptConfigItemKey, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScriptConfigItemKeys(u8);
impl ScriptConfigItemKeys {
    /// `BaseBitSet::Test`.
    #[must_use]
    pub const fn test(self, key: ScriptConfigItemKey) -> bool {
        crate::base_bitset_type::test(self.0 as u64, key.0)
    }
    /// `BaseBitSet::Set`.
    pub const fn set(&mut self, key: ScriptConfigItemKey) {
        self.0 = crate::base_bitset_type::set_u8(self.0, key.0);
    }
    /// `BaseBitSet::All(other)`: every element of `other` is in the set.
    #[must_use]
    pub const fn all(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl Info {
    /// `GetConfigItem`: get the description of a certain Script config option: the first
    /// setting named `name`, or null if there is no such setting.
    pub(crate) fn get_config_item(&self, name: &[u8]) -> *const ScriptConfigItem {
        self.config_list
            .iter()
            .find(|item| item.name.as_slice() == name)
            .map_or(std::ptr::null(), std::ptr::from_ref)
    }

    /// `GetSettingDefaultValue`: get the default value for a setting, or -1 if there is no
    /// such setting.
    pub(crate) fn get_setting_default_value(&self, name: &[u8]) -> i32 {
        self.config_list
            .iter()
            .find(|item| item.name.as_slice() == name)
            /* There is no such setting */
            .map_or(-1, |item| item.default_value)
    }

    /// A record of `kind` with the members' initial values.
    fn new(shell: *mut ScriptInfo, kind: ScriptInfoKind) -> Self {
        Self {
            shell,
            kind,
            main_script: NativeVec::new(),
            tar_file: NativeVec::new(),
            author: NativeVec::new(),
            name: NativeVec::new(),
            short_name: NativeVec::new(),
            description: NativeVec::new(),
            date: NativeVec::new(),
            instance_name: NativeVec::new(),
            version: 0,
            url: NativeVec::new(),
            config_list: NativeVec::new(),
            min_loadable_version: 0,
            use_as_random: false,
            is_developer_only: false,
            api_version: NativeVec::new(),
            category: NativeVec::new(),
        }
    }
}

/// The tail of `ScriptInfo::AddSetting`, after its table walk: complete the setting and
/// append it to the record's `config_list`. Returns false where the original throws "please define all properties of
/// a setting (min/max not allowed for booleans)", with nothing appended. `name` has its
/// `=` and `,` already replaced.
pub fn add_setting(
    config_list: &mut NativeVec<ScriptConfigItem>,
    name: &[u8],
    description: &[u8],
    properties: &SettingProperties,
) -> bool {
    let mut present = properties.present;
    let mut default_value = properties.default_value;

    /* Check if default_value is set. Although required, this was changed with
     * 14.0, and as such, older AIs don't use it yet. So we convert the older
     * values into a default_value. */
    if !present.test(ScriptConfigItemKey::DEFAULT_VALUE) {
        /* Easy/medium/hard should all three be defined. */
        if !present.test(ScriptConfigItemKey::MEDIUM_VALUE) {
            return false;
        }

        default_value = properties.medium_value;
        present.set(ScriptConfigItemKey::DEFAULT_VALUE);
    }

    /* Make sure all required properties are defined */
    let mut required = ScriptConfigItemKeys::default();
    required.set(ScriptConfigItemKey::NAME);
    required.set(ScriptConfigItemKey::DESCRIPTION);
    required.set(ScriptConfigItemKey::DEFAULT_VALUE);
    required.set(ScriptConfigItemKey::FLAGS);
    if !properties.flags.test(ScriptConfigFlag::BOOLEAN) {
        required.set(ScriptConfigItemKey::MIN_VALUE);
        required.set(ScriptConfigItemKey::MAX_VALUE);
    }

    if !present.all(required) {
        return false;
    }

    config_list.push(ScriptConfigItem {
        name: NativeVec::from_vec(name.to_vec()),
        description: NativeVec::from_vec(description.to_vec()),
        min_value: properties.min_value,
        max_value: properties.max_value,
        default_value,
        step_size: properties.step_size,
        flags: properties.flags,
        labels: NativeVec::new(),
        complete_labels: false,
    });
    true
}

/// The start of `ScriptInfo::AddLabels`: the index of the last setting named `name`, as
/// the original's loop keeps the last match, or `None` for a setting not defined.
#[must_use]
pub fn labels_begin(config_list: &[ScriptConfigItem], name: &[u8]) -> Option<usize> {
    config_list
        .iter()
        .rposition(|item| item.name.as_slice() == name)
}

/// The end of `ScriptInfo::AddLabels`, once its walk is complete: check the labels of
/// the setting for completeness.
pub fn labels_finish(config: &mut ScriptConfigItem) {
    /* Check labels for completeness */
    config.complete_labels = true;
    let mut value = config.min_value;
    while value <= config.max_value {
        if config.label(value).is_none() {
            config.complete_labels = false;
            break;
        }
        value = value.wrapping_add(1);
    }
}

/// The shell's allocation of its record, with the members' initial values.
#[allow(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_info_new(shell: *mut ScriptInfo, kind: u8) -> *mut Info {
    Box::into_raw(Box::new(Info::new(shell, ScriptInfoKind::from_base(kind))))
}

/// The shell's release of its record, from its destructor.
///
/// # Safety
/// The shell transfers its sole live allocation at destruction; no reference into the
/// record is live.
#[allow(unsafe_code, reason = "the exported symbol and the shell's allocation")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_info_free(info: *mut Info) {
    // SAFETY: The caller's contract.
    drop(unsafe { Box::from_raw(info) });
}

/// [`Info::add_setting`] for `ScriptInfo::AddSetting`'s native frame.
///
/// # Safety
/// `info` is the frame's live record, `properties` its walk's result and both spans are
/// readable for the call.
#[allow(
    unsafe_code,
    reason = "the exported symbol and the native frame's record"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_info_add_setting(
    info: *mut Info,
    name: ByteSpan,
    description: ByteSpan,
    properties: *const SettingProperties,
) -> u8 {
    // SAFETY: The caller's contract; the borrows end with the call, which calls nothing.
    u8::from(unsafe {
        add_setting(
            &mut (*info).config_list,
            name.bytes(),
            description.bytes(),
            &*properties,
        )
    })
}

/// [`Info::labels_begin`] for `ScriptInfo::AddLabels`' native frame: the index, or
/// `usize::MAX` for a setting not defined.
///
/// # Safety
/// `info` is the frame's live record and `name` is readable for the call.
#[allow(
    unsafe_code,
    reason = "the exported symbol and the native frame's record"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_info_labels_begin(
    info: *const Info,
    name: ByteSpan,
) -> usize {
    // SAFETY: The caller's contract; the borrow ends with the call.
    unsafe { labels_begin(&(*info).config_list, name.bytes()) }.unwrap_or(usize::MAX)
}

/// `config->labels[value] = text` for `ScriptInfo::AddLabels`' native frame, once per pair,
/// directly after the pair's conversions succeed.
///
/// # Safety
/// `info` is the frame's live record, `index` the one `labels_begin` gave in this frame
/// and `text` is readable for the call.
#[allow(
    unsafe_code,
    reason = "the exported symbol and the native frame's record"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_info_label_insert(
    info: *mut Info,
    index: usize,
    value: i32,
    text: ByteSpan,
) {
    // SAFETY: The caller's contract; the borrow ends with the call, which calls nothing.
    unsafe { (&mut (*info).config_list)[index].set_label(value, text.bytes()) };
}

/// [`Info::labels_finish`] for `ScriptInfo::AddLabels`' native frame.
///
/// # Safety
/// As [`openttd_rust_script_info_label_insert`].
#[allow(
    unsafe_code,
    reason = "the exported symbol and the native frame's record"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_info_labels_finish(info: *mut Info, index: usize) {
    // SAFETY: The caller's contract; the borrow ends with the call, which calls nothing.
    unsafe { labels_finish(&mut (&mut (*info).config_list)[index]) };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A setting named `name` with the walk's `properties`.
    struct Setting {
        name: &'static [u8],
        properties: SettingProperties,
    }

    /// [`add_setting`] of `setting`.
    fn add(list: &mut NativeVec<ScriptConfigItem>, setting: &Setting) -> bool {
        add_setting(list, setting.name, b"A setting", &setting.properties)
    }

    /// The properties of a complete ranged setting, as the walk leaves them.
    fn ranged(name: &'static [u8], present: &[ScriptConfigItemKey]) -> Setting {
        let mut keys = ScriptConfigItemKeys::default();
        for &key in present {
            keys.set(key);
        }
        Setting {
            name,
            properties: SettingProperties {
                min_value: 0,
                max_value: 10,
                default_value: 0,
                step_size: 1,
                flags: ScriptConfigFlags::default(),
                medium_value: 7,
                present: keys,
            },
        }
    }

    fn with_range(list: &mut NativeVec<ScriptConfigItem>, name: &'static [u8], min: i32, max: i32) {
        let mut properties = ranged(
            name,
            &[
                ScriptConfigItemKey::NAME,
                ScriptConfigItemKey::DESCRIPTION,
                ScriptConfigItemKey::MIN_VALUE,
                ScriptConfigItemKey::MAX_VALUE,
                ScriptConfigItemKey::DEFAULT_VALUE,
                ScriptConfigItemKey::FLAGS,
            ],
        );
        properties.properties.min_value = min;
        properties.properties.max_value = max;
        assert!(add(list, &properties));
    }

    /// Test 1: `labels[value] = text` keeps one label per value, ordered by value, and a
    /// later pair replaces an equal value's text; completeness covers `min..=max` and fails
    /// at one gap.
    #[test]
    fn labels_insert_replace_and_check_completeness() {
        let mut list = NativeVec::new();
        with_range(&mut list, b"speed", -1, 2);
        let item = &mut list[0];
        item.set_label(2, b"two");
        item.set_label(-1, b"minus one");
        item.set_label(0, b"zero");
        item.set_label(2, b"TWO");
        let labels: Vec<(i32, &[u8])> = item
            .labels
            .iter()
            .map(|label| (label.value, label.text.as_slice()))
            .collect();
        assert_eq!(labels, [(-1, &b"minus one"[..]), (0, b"zero"), (2, b"TWO")]);
        labels_finish(&mut list[0]);
        assert!(!list[0].complete_labels, "1 has no label");
        list[0].set_label(1, b"one");
        labels_finish(&mut list[0]);
        assert!(list[0].complete_labels);
    }

    /// Test 2: `AddLabels` labels the last setting of a name.
    #[test]
    fn labels_begin_takes_the_last_setting_of_a_name() {
        let mut list = NativeVec::new();
        with_range(&mut list, b"speed", 0, 1);
        with_range(&mut list, b"other", 0, 1);
        with_range(&mut list, b"speed", 0, 1);
        assert_eq!(labels_begin(&list, b"speed"), Some(2));
        assert_eq!(labels_begin(&list, b"other"), Some(1));
        assert_eq!(labels_begin(&list, b"missing"), None);
    }

    /// Test 3: the default comes from `medium_value` when absent; a missing property refuses
    /// the setting, and a boolean needs no range.
    #[test]
    fn add_setting_completes_or_refuses() {
        use ScriptConfigItemKey as K;
        let mut list = NativeVec::new();
        let medium = ranged(
            b"medium",
            &[
                K::NAME,
                K::DESCRIPTION,
                K::MIN_VALUE,
                K::MAX_VALUE,
                K::MEDIUM_VALUE,
                K::FLAGS,
            ],
        );
        assert!(add(&mut list, &medium));
        assert_eq!(list[0].default_value, 7);
        assert_eq!(list[0].name.as_slice(), b"medium");

        let neither = ranged(
            b"neither",
            &[
                K::NAME,
                K::DESCRIPTION,
                K::MIN_VALUE,
                K::MAX_VALUE,
                K::FLAGS,
            ],
        );
        assert!(!add(&mut list, &neither));
        let no_max = ranged(
            b"no_max",
            &[
                K::NAME,
                K::DESCRIPTION,
                K::MIN_VALUE,
                K::DEFAULT_VALUE,
                K::FLAGS,
            ],
        );
        assert!(!add(&mut list, &no_max));
        let no_flags = ranged(
            b"no_flags",
            &[
                K::NAME,
                K::DESCRIPTION,
                K::MIN_VALUE,
                K::MAX_VALUE,
                K::DEFAULT_VALUE,
            ],
        );
        assert!(!add(&mut list, &no_flags));
        assert_eq!(list.len(), 1);

        let mut boolean = ranged(
            b"boolean",
            &[K::NAME, K::DESCRIPTION, K::DEFAULT_VALUE, K::FLAGS],
        );
        boolean.properties.flags = ScriptConfigFlags::from_element(ScriptConfigFlag::BOOLEAN);
        assert!(add(&mut list, &boolean));
        let mut ranged_bool = boolean;
        ranged_bool.properties.flags = ScriptConfigFlags::default();
        assert!(
            !add(&mut list, &ranged_bool),
            "a non-boolean needs its range"
        );
        assert_eq!(list.len(), 2);
    }
}
