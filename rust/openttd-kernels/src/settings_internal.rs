/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types used internally for the settings configurations (`settings_internal.h`).
//!
//! A [`SettingDesc`] is one row of a table of [`crate::table::settings`], a static that never
//! changes. C++ sees its first member, [`SettingDescRecord`]. The original's classes are the
//! alternatives of [`Body`]; the bodies of their methods are in [`crate::settings`].

use crate::saveload::VarTypes;
use crate::saveload::descriptor::SaveLoad;
use crate::services_assert::native_assert;
use crate::strings_type::StringID;

/// `SettingFlag`: how a setting shows up, and where it applies and is stored.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingFlag(u8);
impl SettingFlag {
    /// A value of zero is possible and has a custom string (the one after `strval`).
    pub const GuiZeroIsSpecial: Self = Self(0);
    /// The value represents a limited number of string-options (internally integer) presented
    /// as dropdown.
    pub const GuiDropdown: Self = Self(1);
    /// The number represents money, so when reading value multiply by exchange rate.
    pub const GuiCurrency: Self = Self(2);
    /// This setting only applies to network games.
    pub const NetworkOnly: Self = Self(3);
    /// This setting does not apply to network games; it may not be changed during the game.
    pub const NoNetwork: Self = Self(4);
    /// This setting cannot be changed in a game.
    pub const NewgameOnly: Self = Self(5);
    /// This setting can be changed in the scenario editor (only makes sense when
    /// [`Self::NewgameOnly`] is set).
    pub const SceneditToo: Self = Self(6);
    /// This setting can only be changed in the scenario editor.
    pub const SceneditOnly: Self = Self(7);
    /// This setting can be different for each company (saved in company struct).
    pub const PerCompany: Self = Self(8);
    /// Do not save with savegame, basically client-based.
    pub const NotInSave: Self = Self(9);
    /// Do not save to config file.
    pub const NotInConfig: Self = Self(10);
    /// Do not synchronize over network (but it is saved if [`Self::NotInSave`] is not set).
    pub const NoNetworkSync: Self = Self(11);
    /// This setting is a sandbox setting.
    pub const Sandbox: Self = Self(12);
}

/// `SettingFlags`: a set of [`SettingFlag`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingFlags(pub(crate) u16);
openttd_core::impl_enum_bitset!(SettingFlags, SettingFlag, u16; EMPTY, test, set);
impl SettingFlags {
    /// `SettingFlags({flags...})`.
    pub(crate) const fn new(flags: &[SettingFlag]) -> Self {
        let mut all = Self::EMPTY;
        let mut i = 0;
        while i < flags.len() {
            all = all.set(flags[i]);
            i += 1;
        }
        all
    }
}

/// `SettingCategory`: a grouping of the settings.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingCategory(pub(crate) u8);
crate::enum_type::impl_underlying!(SettingCategory, u8; to_underlying);
impl SettingCategory {
    /// No category.
    pub const SC_NONE: Self = Self(0);
    /// Settings displayed in the list of basic settings.
    pub const SC_BASIC_LIST: Self = Self(1 << 0);
    /// Settings displayed in the list of advanced settings.
    pub const SC_ADVANCED_LIST: Self = Self(1 << 1);
    /// Settings displayed in the list of expert settings.
    pub const SC_EXPERT_LIST: Self = Self(1 << 2);
    /// Basic settings are part of all lists.
    pub const SC_BASIC: Self = Self(1 << 0 | 1 << 1 | 1 << 2);
    /// Advanced settings are part of advanced and expert list.
    pub const SC_ADVANCED: Self = Self(1 << 1 | 1 << 2);
    /// Expert settings can only be seen in the expert list.
    pub const SC_EXPERT: Self = Self(1 << 2);
}

/// `SettingType`: type of settings for filtering.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingType(u8);
crate::enum_type::impl_underlying!(SettingType, u8; to_underlying, from_underlying);
impl SettingType {
    /// Game setting.
    pub const ST_GAME: Self = Self(0);
    /// Company setting.
    pub const ST_COMPANY: Self = Self(1);
    /// Client setting.
    pub const ST_CLIENT: Self = Self(2);
    /// Used in setting filter to match all types.
    pub const ST_ALL: Self = Self(3);
}

/// The class of a descriptor, for C++.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingKind(u8);
impl SettingKind {
    /// An `IntSettingDesc` that is no `BoolSettingDesc`.
    pub const Int: Self = Self(0);
    /// A `BoolSettingDesc`.
    pub const Bool: Self = Self(1);
    /// A `StringSettingDesc`.
    pub const String: Self = Self(2);
    /// A `ListSettingDesc`.
    pub const List: Self = Self(3);
}

crate::abi::shared_records! {
    fn abi_record;
    /// The members of a descriptor that C++ windows read in place. The four numbers are those of
    /// an `IntSettingDesc`, and zero in the others.
    #[derive(Debug)]
    "OpenTTDSettingDesc" ["setting_desc"] => pub struct SettingDescRecord {
        /// Handles how a setting would show up in the GUI (text/currency, etc.).
        pub flags: SettingFlags => "SettingFlags",
        /// Assigned categories of the setting.
        pub cat: SettingCategory => "SettingCategory",
        /// The class of the descriptor.
        pub kind: SettingKind => "OpenTTDSettingKind",
        /// Minimum values.
        pub min: i32,
        /// Maximum values.
        pub max: u32,
        /// The interval to use between settings in the 'settings' window. If interval is '0' the
        /// interval is dynamically determined.
        pub interval: i32,
    }
    /// The two parameters of `IntSettingDesc::GetValueParams`.
    #[derive(Debug)]
    "OpenTTDSettingValueParams" ["setting_value_params"] => pub struct SettingValueParams {
        /// The string that describes the value.
        pub str: StringID => "StringID",
        /// The number in the string.
        pub value: i32,
        /// Whether there is a number.
        pub has_value: bool,
    }
    /// The members of `WindowDesc` that the rows of `window_settings.ini` address.
    #[derive(Debug)]
    #[expect(
        clippy::struct_field_names,
        reason = "the original's member names, which the C++ windows and the setting table use"
    )]
    "OpenTTDWindowPreferences" ["window_preferences"] => pub struct WindowPreferences {
        /// Preferred stickyness.
        pub pref_sticky: bool,
        /// User-preferred width of the window. Zero if unset.
        pub pref_width: i16,
        /// User-preferred height of the window. Zero if unset.
        pub pref_height: i16,
    }
}

/// The category and the bounds of an `IntSettingDesc`.
pub(crate) struct Limits {
    pub(crate) cat: SettingCategory,
    pub(crate) min: i32,
    pub(crate) max: u32,
    pub(crate) interval: i32,
}
impl Limits {
    /// Those of a descriptor that has none.
    pub(crate) const NONE: Self = Self {
        cat: SettingCategory::SC_NONE,
        min: 0,
        max: 0,
        interval: 0,
    };
}

/// `IntSettingDesc::PreChangeCheck`: a check to be performed before the setting gets changed. The
/// passed integer may be changed by the check if that is important, for example to remove some
/// unwanted bit. The return value denotes whether the value, potentially after the changes, is
/// allowed to be used/set in the configuration.
type PreChangeCheck = fn(&mut i32) -> bool;
/// `IntSettingDesc::GetValueParamsCallback`: the string that describes a value, and the number in
/// it where it has one.
type GetValueParamsCallback = fn(&IntSettingDesc, i32) -> (StringID, Option<i32>);
/// `IntSettingDesc::GetRangeCallback`.
type GetRangeCallback = fn(&IntSettingDesc) -> (i32, u32);
/// `OneOfManySettingDesc::OnConvert`: callback prototype for conversion error.
pub(crate) type OnConvert = fn(&[u8]) -> Option<u32>;

/// `IntSettingDesc`: base integer type, including boolean, settings. Only these are shown in the
/// settings UI. The category and the bounds are in [`SettingDescRecord`].
pub(crate) struct IntSettingDesc {
    /// Default value given when none is present.
    pub(crate) def: i32,
    /// (translated) string with descriptive text; gui and console.
    pub(crate) str: StringID,
    /// (Translated) string with help text; gui only.
    pub(crate) str_help: StringID,
    /// (Translated) first string describing the value.
    pub(crate) str_val: StringID,
    /// Callback to check for the validity of the setting.
    pub(crate) pre_check: Option<PreChangeCheck>,
    /// Callback when the setting has been changed.
    pub(crate) post_callback: Option<fn(i32)>,
    pub(crate) get_title_cb: Option<fn(&Self) -> StringID>,
    pub(crate) get_help_cb: Option<fn(&Self) -> StringID>,
    pub(crate) get_value_params_cb: Option<GetValueParamsCallback>,
    /// Callback to set the correct default value.
    pub(crate) get_def_cb: Option<fn(&Self) -> i32>,
    pub(crate) get_range_cb: Option<GetRangeCallback>,
}

/// `StringSettingDesc`: string settings.
pub(crate) struct StringSettingDesc {
    /// Default value given when none is present.
    pub(crate) def: &'static [u8],
    /// Maximum length of the string, 0 means no maximum length.
    pub(crate) max_length: u32,
    /// Callback to check for the validity of the setting: as for an integer, it may change the
    /// string, for example to remove unwanted white space.
    pub(crate) pre_check: Option<fn(&mut Vec<u8>) -> bool>,
    /// Callback when the setting has been changed.
    pub(crate) post_callback: Option<fn(&[u8])>,
}

/// The original's classes of descriptors.
pub(crate) enum Body {
    /// `IntSettingDesc`.
    Int(IntSettingDesc),
    /// `BoolSettingDesc`: boolean setting.
    Bool(IntSettingDesc),
    /// `OneOfManySettingDesc`: one of many setting, with the possible values for this type and the
    /// callback procedure when loading value mechanism fails.
    OneOfMany(IntSettingDesc, &'static [&'static [u8]], Option<OnConvert>),
    /// `ManyOfManySettingDesc`: many of many setting.
    ManyOfMany(IntSettingDesc, &'static [&'static [u8]]),
    /// `StringSettingDesc`.
    String(StringSettingDesc),
    /// `ListSettingDesc`: list/array settings, with the default value given when none is present.
    List(&'static [u8]),
}

/// `SettingDesc`: properties of config file settings.
#[repr(C)]
pub struct SettingDesc {
    /// The members C++ reads; first, so that both languages share the descriptor's address.
    pub(crate) record: SettingDescRecord,
    /// Setting has to be loaded directly at startup?
    pub(crate) startup: bool,
    /// Internal structure (going to savegame, parts to config).
    pub(crate) save: SaveLoad,
    pub(crate) body: Body,
}

impl core::fmt::Debug for SettingDesc {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SettingDesc")
            .field("name", &self.name())
            .field("record", &self.record)
            .field("startup", &self.startup)
            .finish_non_exhaustive()
    }
}

impl SettingDesc {
    /// A row of a table.
    pub(crate) const fn new(
        flags: SettingFlags,
        startup: bool,
        save: SaveLoad,
        Limits {
            cat,
            min,
            max,
            interval,
        }: Limits,
        body: Body,
    ) -> Self {
        let kind = match &body {
            Body::Int(_) | Body::OneOfMany(..) | Body::ManyOfMany(..) => SettingKind::Int,
            Body::Bool(_) => SettingKind::Bool,
            Body::String(_) => SettingKind::String,
            Body::List(_) => SettingKind::List,
        };
        Self {
            record: SettingDescRecord {
                flags,
                cat,
                kind,
                min,
                max,
                interval,
            },
            startup,
            save,
            body,
        }
    }

    /// `GetName`: get the name of this setting.
    pub(crate) fn name(&self) -> &[u8] {
        self.save.name()
    }

    /// `flags.Test(flag)`.
    #[must_use]
    pub fn test(&self, flag: SettingFlag) -> bool {
        self.record.flags.test(flag)
    }

    /// Assigned categories of the setting (`cat`).
    #[must_use]
    pub const fn cat(&self) -> SettingCategory {
        self.record.cat
    }

    /// The class of the descriptor (`kind`).
    #[must_use]
    pub const fn kind(&self) -> SettingKind {
        self.record.kind
    }

    /// Minimum value (`min`).
    #[must_use]
    pub const fn min(&self) -> i32 {
        self.record.min
    }

    /// Maximum value (`max`).
    #[must_use]
    pub const fn max(&self) -> u32 {
        self.record.max
    }

    /// The interval to use between settings in the settings window (`interval`).
    #[must_use]
    pub const fn interval(&self) -> i32 {
        self.record.interval
    }

    /// `IsBoolSetting`: check whether this setting is a boolean type setting.
    #[must_use]
    pub fn is_bool_setting(&self) -> bool {
        self.record.kind == SettingKind::Bool
    }

    /// `GetVarMemType(save.conv)`.
    pub(crate) fn mem_type(&self) -> VarTypes {
        self.save.mem_type()
    }

    /// The integer descriptor, where `IsIntSetting()`: whether this setting is an integer type
    /// setting.
    pub(crate) fn int(&self) -> Option<&IntSettingDesc> {
        match &self.body {
            Body::Int(int)
            | Body::Bool(int)
            | Body::OneOfMany(int, ..)
            | Body::ManyOfMany(int, ..) => Some(int),
            Body::String(_) | Body::List(_) => None,
        }
    }

    /// The string descriptor, where `IsStringSetting()`: whether this setting is a string type
    /// setting.
    pub(crate) fn string(&self) -> Option<&StringSettingDesc> {
        match &self.body {
            Body::String(string) => Some(string),
            _ => None,
        }
    }

    /// `AsIntSetting`: get the setting description of this setting as an integer setting.
    pub(crate) fn as_int_setting(&self) -> &IntSettingDesc {
        native_assert!(self.int().is_some());
        self.int()
            .unwrap_or_else(|| crate::services_assert::not_reached())
    }

    /// `AsIntSetting`: verify this descriptor is an integer-like setting (running the native
    /// assertion) and return it.
    #[must_use]
    pub fn as_int_setting_ref(&self) -> &Self {
        let _ = self.as_int_setting();
        self
    }

    /// `AsStringSetting`: get the setting description of this setting as a string setting.
    pub(crate) fn as_string_setting(&self) -> &StringSettingDesc {
        native_assert!(self.string().is_some());
        self.string()
            .unwrap_or_else(|| crate::services_assert::not_reached())
    }
}
