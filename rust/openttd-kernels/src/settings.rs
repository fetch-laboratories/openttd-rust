/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! All actions handling the settings (`settings.cpp`): lookup, validation and change of a
//! setting, its text in the configuration files and the console, and the walks over the tables.
//! C++ still opens and saves the files (#1321).
//!
//! Contract: every entry holds the game-state mutex, runs at startup, or runs in the crash
//! handler. A descriptor is a static that never changes. `object` is the live record the
//! descriptor's table is for, or anything for a descriptor of a global. A value is loaded or
//! stored field-sized at its address, and no borrow of a record or of a string spans a callback:
//! a callback may change other settings.
//!
//! The crash handler reaches [`SettingDesc::format_value`], [`SettingDesc::is_default_value`]
//! and the lists of tables, which take no lock.

use crate::command::PostedCommand;
use crate::company_type::CompanyID;
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEFAULT, CC_ERROR, CC_HELP, CC_INFO};
use crate::currency::{Currencies, currency_spec};
use crate::debug::Bytes;
use crate::game_state::GameState;
use crate::gamelog;
use crate::gamelog_internal::GamelogActionType;
use crate::industrytype::NativeVec;
use crate::ini_type::{IniItem, IniLoadFile};
use crate::math::{clamp, clamp_u};
use crate::network_command::CommandCallback;
use crate::openttd::{GameMode, save_config};
use crate::owned_bytes;
use crate::saveload::descriptor::var_size;
use crate::saveload::{VarTypes, read_value, write_integer};
use crate::services::{ByteSpan, ffi_slice};
use crate::services_assert::{native_assert, not_reached};
use crate::session::game_mode;
use crate::settings_internal::{
    Body, SettingDesc, SettingFlag, SettingType, SettingValueParams, WindowPreferences,
};
use crate::settings_table::{
    CmdChangeCompanySetting, CmdChangeSetting, Range, network_server, networking, services,
};
use crate::settings_type::{
    CompanySettings, GameSettings, settings_client, settings_game, settings_newgame,
};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::settings::{
    COMPANY_SETTINGS, CURRENCY_SETTINGS, DIFFICULTY_SETTINGS, ECONOMY_SETTINGS, GAME_SETTINGS,
    GUI_SETTINGS, LINKGRAPH_SETTINGS, LOCALE_SETTINGS, MISC_SETTINGS, MULTIMEDIA_SETTINGS,
    NETWORK_PRIVATE_SETTINGS, NETWORK_SECRETS_SETTINGS, NETWORK_SETTINGS, NEWS_DISPLAY_SETTINGS,
    OLD_GAMEOPT_SETTINGS, PATHFINDING_SETTINGS, SCRIPT_SETTINGS, WINDOW_SETTINGS, WORLD_SETTINGS,
};
use crate::table::strings::{
    STR_CONFIG_ERROR, STR_CONFIG_ERROR_ARRAY, STR_CONFIG_ERROR_INVALID_VALUE,
    STR_CONFIG_ERROR_TRAILING_CHARACTERS, STR_CONFIG_SETTING_OFF, STR_CONFIG_SETTING_ON, STR_NULL,
};
use crate::window_func::set_window_classes_dirty;
use crate::window_type::WindowClass;
use openttd_core::bitmath_func::{SetBitIterator, set_bit};
use openttd_core::string_consumer::StringConsumer;
use std::ffi::c_void;

/// `SettingTable`: the rows of one table.
pub(crate) type SettingTable = &'static [SettingDesc];

/// `_settings_error_list`: errors while loading minimal settings, each the detailed message under
/// `STR_CONFIG_ERROR`.
static SETTINGS_ERROR_LIST: GameState<Vec<EncodedString>> = GameState::new(Vec::new());

/// `GenericSettingTables`: list of all the generic setting tables.
///
/// There are a few tables that are special and not processed like the rest:
/// - `_currency_settings`
/// - `_misc_settings`
/// - `_company_settings`
/// - `_win32_settings`
///
/// As such, they are not part of this list.
pub(crate) const GENERIC_SETTING_TABLES: [SettingTable; 12] = [
    DIFFICULTY_SETTINGS,
    ECONOMY_SETTINGS,
    GAME_SETTINGS,
    GUI_SETTINGS,
    LINKGRAPH_SETTINGS,
    LOCALE_SETTINGS,
    MULTIMEDIA_SETTINGS,
    NETWORK_SETTINGS,
    NEWS_DISPLAY_SETTINGS,
    PATHFINDING_SETTINGS,
    SCRIPT_SETTINGS,
    WORLD_SETTINGS,
];

/// `PrivateSettingTables`: list of all the private setting tables.
const PRIVATE_SETTING_TABLES: [SettingTable; 1] = [NETWORK_PRIVATE_SETTINGS];

/// `SecretSettingTables`: list of all the secrets setting tables.
const SECRET_SETTING_TABLES: [SettingTable; 1] = [NETWORK_SECRETS_SETTINGS];

/// `GetSaveLoadSettingTable`: a single table with all settings that should be stored/loaded in the
/// savegame.
pub(crate) fn get_save_load_setting_table() -> impl Iterator<Item = &'static SettingDesc> + Clone {
    [
        DIFFICULTY_SETTINGS,
        ECONOMY_SETTINGS,
        GAME_SETTINGS,
        LINKGRAPH_SETTINGS,
        LOCALE_SETTINGS,
        PATHFINDING_SETTINGS,
        SCRIPT_SETTINGS,
        WORLD_SETTINGS,
    ]
    .into_iter()
    .flatten()
}

/// The address of a settings record, as the `object` of its table.
fn object_of<T>(settings: &T) -> *mut c_void {
    std::ptr::from_ref(settings).cast_mut().cast()
}

/// `&_settings_client.company`.
fn client_company() -> *mut c_void {
    settings_client().company.as_ptr().cast()
}

/// `GetGameSettings()`: the settings-object applicable for the current situation: the newgame
/// settings when we're in the main menu and otherwise the settings of the current game.
fn get_game_settings() -> &'static GameSettings {
    if game_mode() == GameMode::GM_MENU {
        settings_newgame()
    } else {
        settings_game()
    }
}

/// `_settings_error_list.emplace_back(GetEncodedString(STR_CONFIG_ERROR), detailed_msg)`.
#[expect(unsafe_code, reason = "appends to the module's serialized list")]
fn add_error(string: StringID, args: &[StringParameterData<'_>]) {
    let detailed_msg = get_encoded_string(string, args);
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut *SETTINGS_ERROR_LIST.get() }.push(detailed_msg);
}

/// The errors of `_settings_error_list`, which is empty afterwards.
#[expect(unsafe_code, reason = "takes the module's serialized list")]
fn take_errors() -> Vec<EncodedString> {
    // SAFETY: The module's contract; the borrow ends with the statement.
    std::mem::take(unsafe { &mut *SETTINGS_ERROR_LIST.get() })
}

/// `IsSignedVarMemType`.
fn is_signed_var_mem_type(vt: VarTypes) -> bool {
    matches!(
        vt,
        VarTypes::SLE_VAR_I8
            | VarTypes::SLE_VAR_I16
            | VarTypes::SLE_VAR_I32
            | VarTypes::SLE_VAR_I64
    )
}

/// `OneOfManySettingDesc::ParseSingleValue`: find the index value of a `ONEofMANY` type in a
/// string. `str` is the current value of the setting for which a value needs found, and `many`
/// the full domain of values the `ONEofMANY` setting can have. Returns the integer index of the
/// full-list, or none if not found.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`static_cast<uint32_t>` of an index into a short list"
)]
pub(crate) fn parse_one_of_many<T: AsRef<[u8]>>(str: &[u8], many: &[T]) -> Option<u32> {
    let digit = StringConsumer::new(str).try_read_integer_base::<u32>(10);
    /* check if it's an integer */
    if digit.is_some() {
        return digit;
    }

    let index = many.iter().position(|one| one.as_ref() == str)?;
    Some(index as u32)
}

/// `BoolSettingDesc::ParseSingleValue`: find whether a string was a boolean true or a boolean
/// false. Returns either true/false, or none if no boolean value found.
fn parse_bool(str: &[u8]) -> Option<bool> {
    match str {
        b"true" | b"on" | b"1" => Some(true),
        b"false" | b"off" | b"0" => Some(false),
        _ => None,
    }
}

/// `LookupManyOfMany`: find the set-integer value `MANYofMANY` type in a string. `many` is the
/// full domain of values the `MANYofMANY` setting can have, and `str` the current string value of
/// the setting, each individual of separated by a whitespace, tab or | character. Returns the
/// 'fully' set integer, or none if a set is not found.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`SetBit` takes the bit's number as `uint8_t`"
)]
fn lookup_many_of_many(many: &[&[u8]], str: &[u8]) -> Option<u32> {
    const SEPARATORS: &[u8] = b" \t|";

    let mut res = 0_u32;
    let mut consumer = StringConsumer::new(str);
    while consumer.any_bytes_left() {
        /* skip "whitespace" */
        consumer.skip_until_char_not_in(SEPARATORS);

        let value = consumer.read_until_char_in(SEPARATORS);
        if value.is_empty() {
            break;
        }

        // value found, set it
        set_bit(&mut res, parse_one_of_many(value, many)? as u8);
    }
    Some(res)
}

/// `ParseIntList`: parse a string into a vector of uint32s. Each element in the list is separated
/// by a comma or a space character. Returns the parsed integers, or none upon an error.
fn parse_int_list(str: &[u8]) -> Option<Vec<u32>> {
    let mut comma = false; // do we accept comma?
    let mut result = Vec::new();

    let mut consumer = StringConsumer::new(str);
    loop {
        consumer.skip_until_char_not_in(openttd_core::byte_strings::WHITESPACE_NO_NEWLINE);
        if !consumer.any_bytes_left() {
            break;
        }
        if comma && consumer.read_char_if(b',') {
            /* commas are optional, but we only accept one between values */
            comma = false;
            continue;
        }
        result.push(consumer.try_read_integer_base::<u32>(10)?);
        comma = true;
    }

    /* If we have read comma but no number after it, fail.
     * We have read comma when (n != 0) and comma is not allowed */
    if !result.is_empty() && !comma {
        return None;
    }

    Some(result)
}

/// `LoadIntList`: load parsed string-values into an integer-array (intlist). `str` is the string
/// that contains the values (and will be parsed), `array` the integer-array that will be filled,
/// `nelems` the number of elements the array holds, and `type` the type of elements the array
/// holds (eg INT8, UINT16, etc.). Returns true on success and false on error.
#[expect(unsafe_code, reason = "clears the setting's array at its address")]
fn load_int_list(str: Option<&[u8]>, array: *mut c_void, nelems: usize, r#type: VarTypes) -> bool {
    let elem_size = var_size(r#type);
    let Some(str) = str else {
        // SAFETY: The array has `nelems` elements of integers.
        unsafe { array.cast::<u8>().write_bytes(0, nelems * elem_size) };
        return true;
    };

    let Some(items) = parse_int_list(str).filter(|items| items.len() == nelems) else {
        return false;
    };

    for (i, item) in items.into_iter().enumerate() {
        let p = array.wrapping_byte_add(i * elem_size);
        write_integer(p, r#type.into(), i64::from(item));
    }
    true
}

/// `OneOfManySettingDesc::FormatSingleValue`.
fn format_single_value(many: &[&[u8]], id: u32) -> Vec<u8> {
    match many.get(id as usize) {
        None => id.to_string().into_bytes(),
        Some(one) => one.to_vec(),
    }
}

/// The text of a number as a parameter: a native `int` or `StringID` in a `StringParameter`.
fn text(str: &[u8]) -> StringParameterData<'_> {
    StringParameterData::String(str)
}

/// The integer settings: the methods of `IntSettingDesc` and the classes derived from it.
impl SettingDesc {
    /// `GetTitle`: get the title of the setting. The string should include a `{STRING2}` to show
    /// the current value.
    fn get_title(&self) -> StringID {
        let int = self.as_int_setting();
        int.get_title_cb.map_or(int.str, |callback| callback(int))
    }

    /// `GetHelp`: get the help text of the setting.
    fn get_help(&self) -> StringID {
        let int = self.as_int_setting();
        int.get_help_cb
            .map_or(int.str_help, |callback| callback(int))
    }

    /// `GetValueParams`: get parameters for drawing the value of the setting.
    #[expect(
        clippy::cast_sign_loss,
        reason = "`StringID + int` converts the number to `uint32_t`"
    )]
    fn get_value_params(&self, value: i32) -> (StringID, Option<i32>) {
        let int = self.as_int_setting();
        if let Some(callback) = int.get_value_params_cb {
            return callback(int, value);
        }

        if matches!(self.body, Body::Bool(_)) {
            let str = if value != 0 {
                STR_CONFIG_SETTING_ON
            } else {
                STR_CONFIG_SETTING_OFF
            };
            return (str, None);
        }

        let str_val = int.str_val.base();
        if self.test(SettingFlag::GuiDropdown) {
            let (min_val, _) = self.get_range();
            let str = str_val
                .wrapping_sub(min_val as u32)
                .wrapping_add(value as u32);
            return (StringID::from_base(str), Some(value));
        }

        let zero = value == 0 && self.test(SettingFlag::GuiZeroIsSpecial);
        let str = str_val.wrapping_add(u32::from(zero));
        (StringID::from_base(str), Some(value))
    }

    /// `GetDefaultValue`: get the default value of the setting.
    pub(crate) fn get_default_value(&self) -> i32 {
        let int = self.as_int_setting();
        int.get_def_cb.map_or(int.def, |callback| callback(int))
    }

    /// `GetRange`: get the min/max range for the setting.
    fn get_range(&self) -> (i32, u32) {
        let int = self.as_int_setting();
        int.get_range_cb
            .map_or((self.record.min, self.record.max), |callback| callback(int))
    }

    /// `MakeValueValidAndWrite`: make the value valid and then write it to the setting.
    pub(crate) fn make_value_valid_and_write(&self, object: *mut c_void, val: i32) {
        self.write_int(object, self.make_value_valid(val));
    }

    /// `MakeValueValid`: the value made valid given the limitations of this setting.
    ///
    /// In the case of int settings this is ensuring the value is between the minimum and maximum
    /// value, with a special case for 0 if `SettingFlag::GuiZeroIsSpecial` is set. This is
    /// generally done by clamping the value so it is within the allowed value range. However, for
    /// `SettingFlag::GuiDropdown` the default is used when the value is not valid.
    #[expect(
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "the original's conversions between `int32_t` and `uint32_t`"
    )]
    pub(crate) fn make_value_valid(&self, val: i32) -> i32 {
        let (min_val, max_val) = self.get_range();
        /* We need to take special care of the uint32_t type as we receive from the function
         * a signed integer. While here also bail out on 64-bit settings as those are not
         * supported. Unsigned 8 and 16-bit variables are safe since they fit into a signed
         * 32-bit variable
         * TODO: Support 64-bit settings/variables; requires 64 bit over command protocol! */
        match self.mem_type() {
            VarTypes::SLE_VAR_NULL => val,
            VarTypes::SLE_VAR_BL
            | VarTypes::SLE_VAR_I8
            | VarTypes::SLE_VAR_U8
            | VarTypes::SLE_VAR_I16
            | VarTypes::SLE_VAR_U16
            | VarTypes::SLE_VAR_I32 => {
                /* Override the minimum value. No value below this->min, except special value 0 */
                if self.test(SettingFlag::GuiZeroIsSpecial) && val == 0 {
                    return val;
                }
                let max_val = max_val as i32;
                if !self.test(SettingFlag::GuiDropdown) {
                    /* Clamp value-type setting to its valid range */
                    clamp(val, min_val, max_val)
                } else if val < min_val || val > max_val {
                    /* Reset invalid discrete setting (where different values change gameplay) to its default value */
                    self.get_default_value()
                } else {
                    val
                }
            }
            VarTypes::SLE_VAR_U32 => {
                /* Override the minimum value. No value below this->min, except special value 0 */
                let unsigned = val as u32;
                if self.test(SettingFlag::GuiZeroIsSpecial) && unsigned == 0 {
                    return val;
                }
                if !self.test(SettingFlag::GuiDropdown) {
                    /* Clamp value-type setting to its valid range */
                    clamp_u(unsigned, min_val as u32, max_val) as i32
                } else if unsigned < min_val as u32 || unsigned > max_val {
                    /* Reset invalid discrete setting to its default value */
                    self.get_default_value()
                } else {
                    val
                }
            }
            _ => not_reached(),
        }
    }

    /// `IntSettingDesc::Write`: set the value of a setting.
    fn write_int(&self, object: *mut c_void, val: i32) {
        write_integer(self.save.address(object), self.save.conv(), i64::from(val));
    }

    /// `IntSettingDesc::Read`: read the integer from the the actual setting.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`(int32_t)ReadValue(ptr, conv)`"
    )]
    pub(crate) fn read_int(&self, object: *mut c_void) -> i32 {
        read_value(self.save.address(object), self.save.conv()) as i32
    }

    /// `ParseValue`: convert a string representation (external) of an integer-like setting to an
    /// integer. Returns the value from the parse string, or the default value of the setting.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original casts away the high bits, and converts `uint32_t` to `int32_t`"
    )]
    fn parse_value(&self, str: &[u8]) -> i32 {
        let value = match &self.body {
            Body::Int(_) => {
                let mut consumer = StringConsumer::new(str);
                /* The actual settings value might be int32 or uint32. Read as int64 and just cast away the high bits. */
                let value = consumer.try_read_integer_base::<i64>(10);
                if value.is_some() && consumer.any_bytes_left() {
                    add_error(STR_CONFIG_ERROR_TRAILING_CHARACTERS, &[text(self.name())]);
                }
                value.map(|value| value as i32)
            }
            Body::Bool(_) => parse_bool(str).map(i32::from),
            Body::OneOfMany(_, many, many_cnvt) => {
                /* if the first attempt of conversion from string to the appropriate value fails,
                 * look if we have defined a converter from old value to new value. */
                parse_one_of_many(str, many)
                    .or_else(|| many_cnvt.and_then(|many_cnvt| many_cnvt(str)))
                    .map(|value| value as i32)
            }
            Body::ManyOfMany(_, many) => lookup_many_of_many(many, str).map(|value| value as i32),
            Body::String(_) | Body::List(_) => not_reached(),
        };
        value.unwrap_or_else(|| {
            add_error(
                STR_CONFIG_ERROR_INVALID_VALUE,
                &[text(str), text(self.name())],
            );
            self.get_default_value()
        })
    }

    /// `IntSettingDesc::ChangeValue`: handle changing a value. This performs validation of the
    /// input value and calls the appropriate callbacks, and saves it when the value is changed.
    pub(crate) fn change_int_value(&self, object: *mut c_void, newval: i32) {
        let int = self.as_int_setting();
        let oldval = self.read_int(object);
        let mut newval = self.make_value_valid(newval);
        if int.pre_check.is_some_and(|check| !check(&mut newval)) {
            return;
        }
        if oldval == newval {
            return;
        }

        self.write_int(object, newval);
        if let Some(post_callback) = int.post_callback {
            post_callback(newval);
        }

        if self.test(SettingFlag::NoNetwork) || self.test(SettingFlag::Sandbox) {
            gamelog::start_action(GamelogActionType::GLAT_SETTING);
            gamelog::setting(self.name(), oldval, newval);
            gamelog::stop_action();
        }

        set_window_classes_dirty(WindowClass::WC_GAME_OPTIONS);
        if self.test(SettingFlag::Sandbox) {
            set_window_classes_dirty(WindowClass::WC_CHEATS);
        }

        if save_config() {
            (services().save_to_config)();
        }
    }
}

/// The string settings: the methods of `StringSettingDesc`.
impl SettingDesc {
    /// `MakeValueValid`: make the value valid given the limitations of this setting.
    ///
    /// In the case of string settings this is ensuring the string contains only accepted Utf8
    /// characters and is at most the maximum length defined in this setting.
    fn make_string_valid(&self, str: &mut Vec<u8>) {
        let max_length = self.as_string_setting().max_length as usize;
        if max_length == 0 || str.len() < max_length {
            return;
        }

        /* In case a maximum length is imposed by the setting, the length
         * includes the '\0' termination for network transfer purposes.
         * Also ensure the string is valid after chopping of some bytes. */
        str.truncate(max_length - 1);
        *str = openttd_core::string_validation::make_valid(
            str,
            openttd_core::string_type::StringValidationSettings::EMPTY,
        );
    }

    /// `StringSettingDesc::Write`: write a string to the actual setting.
    #[expect(unsafe_code, reason = "assigns the setting's string at its address")]
    fn write_string(&self, object: *mut c_void, str: &[u8]) {
        // SAFETY: The descriptor's variable is a string of its own, `save` of the tables checked
        // that, and `str` is live for the call.
        unsafe { owned_bytes::assign(self.save.address(object).cast(), ByteSpan::of(str)) };
    }

    /// `StringSettingDesc::Read`: read the string from the the actual setting; a copy, since a
    /// callback may assign the string.
    #[expect(unsafe_code, reason = "reads the setting's string at its address")]
    fn read_string(&self, object: *mut c_void) -> Vec<u8> {
        // SAFETY: As `write_string`; the borrow ends with the copy.
        unsafe { &*self.save.address(object).cast::<NativeVec<u8>>() }.to_vec()
    }

    /// `StringSettingDesc::ChangeValue`: handle changing a string value. This performs validation
    /// of the input value and calls the appropriate callbacks, and saves it when the value is
    /// changed.
    fn change_string_value(&self, object: *mut c_void, mut newval: Vec<u8>) {
        let string = self.as_string_setting();
        self.make_string_valid(&mut newval);
        if string.pre_check.is_some_and(|check| !check(&mut newval)) {
            return;
        }

        self.write_string(object, &newval);
        if let Some(post_callback) = string.post_callback {
            post_callback(&newval);
        }

        if save_config() {
            (services().save_to_config)();
        }
    }
}

/// The virtual methods of `SettingDesc`, and those of the class itself.
impl SettingDesc {
    /// `FormatValue`: format the value of the setting associated with this object.
    #[expect(
        clippy::cast_sign_loss,
        reason = "`(uint32_t)Read(object)`, and `(uint)Read(object)` of an index or a bit mask"
    )]
    pub(crate) fn format_value(&self, object: *mut c_void) -> Vec<u8> {
        match &self.body {
            Body::Int(_) => {
                let value = self.read_int(object);
                if is_signed_var_mem_type(self.mem_type()) {
                    value.to_string()
                } else {
                    (value as u32).to_string()
                }
                .into_bytes()
            }
            Body::Bool(_) => {
                let val = self.read_int(object) != 0;
                if val {
                    b"true".to_vec()
                } else {
                    b"false".to_vec()
                }
            }
            Body::OneOfMany(_, many, _) => format_single_value(many, self.read_int(object) as u32),
            Body::ManyOfMany(_, many) => {
                let bitmask = self.read_int(object) as u32;
                let mut result = Vec::new();
                for id in SetBitIterator::new(u64::from(bitmask)) {
                    if !result.is_empty() {
                        result.push(b'|');
                    }
                    result.extend(format_single_value(many, u32::from(id)));
                }
                result
            }
            Body::String(_) => {
                let str = self.read_string(object);
                match self.mem_type() {
                    VarTypes::SLE_VAR_STR => str,

                    VarTypes::SLE_VAR_STRQ => {
                        if str.is_empty() {
                            return str;
                        }
                        [b"\"", str.as_slice(), b"\""].concat()
                    }

                    _ => not_reached(),
                }
            }
            /* Convert an integer-array (intlist) to a string representation. Each value
             * is separated by a comma or a space character */
            Body::List(_) => {
                let p = self.save.address(object);
                let conv = self.mem_type();
                // The original reads a Boolean as `int8_t`.
                let conv = if conv == VarTypes::SLE_VAR_BL {
                    VarTypes::SLE_VAR_I8
                } else {
                    conv
                };
                let values: Vec<String> = (0..usize::from(self.save.length()))
                    .map(|i| {
                        let p = p.wrapping_byte_add(i * var_size(conv));
                        read_value(p, conv.into()).to_string()
                    })
                    .collect();
                values.join(",").into_bytes()
            }
        }
    }

    /// `ParseValue`: parse/read the value from the Ini item into the setting associated with this
    /// object. `item` is the Ini item with the content of this setting.
    fn parse_item(&self, item: Option<&IniItem>, object: *mut c_void) {
        match &self.body {
            Body::Int(_) | Body::Bool(_) | Body::OneOfMany(..) | Body::ManyOfMany(..) => {
                let val = match item.and_then(IniItem::value) {
                    Some(value) => self.parse_value(value),
                    None => self.get_default_value(),
                };
                self.make_value_valid_and_write(object, val);
            }
            Body::String(string) => {
                let mut str = match item {
                    None => string.def,
                    Some(item) => item.value().unwrap_or_default(),
                }
                .to_vec();
                self.make_string_valid(&mut str);
                self.write_string(object, &str);
            }
            Body::List(def) => {
                let str = match item {
                    Some(item) => item.value(),
                    None => Some(*def).filter(|def| !def.is_empty()),
                };
                let ptr = self.save.address(object);
                let length = usize::from(self.save.length());
                if !load_int_list(str, ptr, length, self.mem_type()) {
                    add_error(STR_CONFIG_ERROR_ARRAY, &[text(self.name())]);

                    /* Use default */
                    load_int_list(Some(def), ptr, length, self.mem_type());
                }
            }
        }
    }

    /// `IsSameValue`: check whether the value in the Ini item is the same as is saved in this
    /// setting in the object. It might be that determining whether the value is the same is way
    /// more expensive than just writing the value. In those cases this function may
    /// unconditionally return false even though the value might be the same as in the Ini item.
    /// `value` is the item's.
    fn is_same_value(&self, value: &[u8], object: *mut c_void) -> bool {
        match &self.body {
            Body::Int(_) | Body::Bool(_) | Body::OneOfMany(..) | Body::ManyOfMany(..) => {
                let item_value = self.parse_value(value);
                let object_value = self.read_int(object);
                item_value == object_value
            }
            /* The ini parsing removes the quotes, which are needed to retain the spaces in STRQs,
             * so those values are always different in the parsed ini item than they should be. */
            Body::String(_) if self.mem_type() == VarTypes::SLE_VAR_STRQ => false,
            Body::String(_) => self.read_string(object) == value,
            /* Checking for equality is way more expensive than just writing the value. */
            Body::List(_) => false,
        }
    }

    /// `IsDefaultValue`: check whether the value is the same as the default value.
    pub(crate) fn is_default_value(&self, object: *mut c_void) -> bool {
        match &self.body {
            Body::Int(_) | Body::Bool(_) | Body::OneOfMany(..) | Body::ManyOfMany(..) => {
                let object_value = self.read_int(object);
                self.get_default_value() == object_value
            }
            Body::String(string) => self.read_string(object) == string.def,
            /* Defaults of lists are often complicated, and hard to compare. */
            Body::List(_) => false,
        }
    }

    /// `ResetToDefault`: reset the setting to its default value.
    pub(crate) fn reset_to_default(&self, object: *mut c_void) {
        match &self.body {
            Body::Int(_) | Body::Bool(_) | Body::OneOfMany(..) | Body::ManyOfMany(..) => {
                self.write_int(object, self.get_default_value());
            }
            Body::String(string) => self.write_string(object, string.def),
            /* Resetting a list to default is not supported. */
            Body::List(_) => not_reached(),
        }
    }

    /// `IsEditable`: check whether the setting is editable in the current gamemode. `do_command`
    /// is true if this is about checking a command from the server.
    pub(crate) fn is_editable(&self, do_command: bool) -> bool {
        let mode = game_mode();
        if !do_command
            && !self.test(SettingFlag::NoNetworkSync)
            && networking()
            && !network_server()
            && !self.test(SettingFlag::PerCompany)
        {
            return false;
        }
        if do_command && self.test(SettingFlag::NoNetworkSync) {
            return false;
        }
        if self.test(SettingFlag::NetworkOnly) && !networking() && mode != GameMode::GM_MENU {
            return false;
        }
        if self.test(SettingFlag::NoNetwork) && networking() {
            return false;
        }
        if self.test(SettingFlag::NewgameOnly)
            && (mode == GameMode::GM_NORMAL
                || (mode == GameMode::GM_EDITOR && !self.test(SettingFlag::SceneditToo)))
        {
            return false;
        }
        if self.test(SettingFlag::SceneditOnly) && mode != GameMode::GM_EDITOR {
            return false;
        }
        true
    }

    /// `GetType`: return the type of the setting.
    fn get_type(&self) -> SettingType {
        if self.test(SettingFlag::PerCompany) {
            return SettingType::ST_COMPANY;
        }
        if self.test(SettingFlag::NotInSave) {
            SettingType::ST_CLIENT
        } else {
            SettingType::ST_GAME
        }
    }
}

/// `IniLoadSettings`: load values from a group of an `IniFile` structure into the internal
/// representation. `grpname` is the group of the `IniFile` to search in for the new values,
/// `object` the object been loaded, and `only_startup` loads only the startup settings set.
fn ini_load_settings(
    ini: &IniLoadFile,
    settings_table: SettingTable,
    grpname: &[u8],
    object: *mut c_void,
    only_startup: bool,
) {
    let group_def = ini.group(grpname);

    for sd in settings_table {
        if !sd.save.is_currently_valid() || sd.startup != only_startup {
            continue;
        }

        /* For settings.xx.yy load the settings from [xx] yy = ? */
        let (group, s) = match split_at_dot(sd.name()) {
            Some((group, s)) => (ini.group(group).or(group_def), s),
            None => (group_def, sd.name()),
        };

        let item = group
            .and_then(|group| group.item(s))
            /* For settings.xx.yy load the settings from [settings] yy = ? in case the previous
             * did not exist (e.g. loading old config files with a [settings] section */
            .or_else(|| group_def?.item(s))
            /* For settings.xx.zz.yy load the settings from [zz] yy = ? in case the previous
             * did not exist (e.g. loading old config files with a [yapf] section */
            .or_else(|| {
                let (group, s) = split_at_dot(s)?;
                ini.group(group)?.item(s)
            });

        sd.parse_item(item, object);
    }
}

/// The parts of a name before and after its first dot.
fn split_at_dot(name: &[u8]) -> Option<(&[u8], &[u8])> {
    let sc = name.iter().position(|&c| c == b'.')?;
    Some((&name[..sc], &name[sc + 1..]))
}

/// `IniSaveSettings`: save the values of settings to the inifile. `grpname` holds the name of the
/// group (eg. `[network]`) where these will be saved, and `object` is the object been saved.
///
/// The function works as follows: for each item in the `SettingDesc` structure we have a look if
/// the value has changed since we started the game (the original values are reloaded when saving).
/// If settings indeed have changed, we get these and save them.
#[expect(
    unsafe_code,
    reason = "changes the group and the item that the file just returned"
)]
fn ini_save_settings(
    ini: &mut IniLoadFile,
    settings_table: SettingTable,
    grpname: &[u8],
    object: *mut c_void,
) {
    for sd in settings_table {
        /* If the setting is not saved to the configuration
         * file, just continue with the next setting */
        if !sd.save.is_currently_valid() || sd.test(SettingFlag::NotInConfig) {
            continue;
        }

        /* XXX - wtf is this?? (group override?) */
        let (group, s) = split_at_dot(sd.name()).unwrap_or((grpname, sd.name()));
        // SAFETY: The file owns the group and the group the item; this function alone reaches
        // them, and nothing below adds or removes one while the borrow lasts.
        let item = unsafe { &mut *(*ini.get_or_create_group(group)).get_or_create_item(s) };

        if item
            .value()
            .is_none_or(|value| !sd.is_same_value(value, object))
        {
            /* The value is different, that means we have to write it to the ini */
            item.set_value(&sd.format_value(object));
        }
    }
}

/// `RemoveEntriesFromIni`: remove all entries from a settings table from an ini-file.
///
/// This is only useful if those entries are moved to another file, and you want to clean up what
/// is left behind.
#[expect(unsafe_code, reason = "changes the group that the file just returned")]
fn remove_entries_from_ini(ini: &mut IniLoadFile, table: SettingTable) {
    for sd in table {
        /* For settings.xx.yy load the settings from [xx] yy = ? */
        let Some((group, s)) = split_at_dot(sd.name()) else {
            continue;
        };

        // SAFETY: The file owns the group, and this function alone reaches it.
        if let Some(group) = unsafe { ini.group_ptr(group).as_mut() } {
            group.remove_item(s);
        }
    }
}

/// The three files of the configuration, of which the original's `HandleSettingDescs` picks one
/// for each table.
#[derive(Clone, Copy)]
enum File {
    Generic,
    Private,
    Secrets,
}

/// `HandleSettingDescs`: common handler for saving/loading variables to the configuration file,
/// without the lists: `proc` with the file, the table, its group and its object.
fn handle_setting_descs(mut proc: impl FnMut(File, SettingTable, &[u8], *mut c_void)) {
    let newgame = object_of(settings_newgame());
    let none = std::ptr::null_mut();
    proc(File::Generic, MISC_SETTINGS, b"misc", none);
    #[cfg(all(windows, not(openttd_dedicated)))]
    proc(File::Generic, win32_settings(), b"win32", none);

    /* The name "patches" is a fallback, as every setting should sets its own group. */

    for table in GENERIC_SETTING_TABLES {
        proc(File::Generic, table, b"patches", newgame);
    }
    for table in PRIVATE_SETTING_TABLES {
        proc(File::Private, table, b"patches", newgame);
    }
    for table in SECRET_SETTING_TABLES {
        proc(File::Secrets, table, b"patches", newgame);
    }

    proc(
        File::Generic,
        CURRENCY_SETTINGS,
        b"currency",
        custom_currency(),
    );
    proc(
        File::Generic,
        COMPANY_SETTINGS,
        b"company",
        client_company(),
    );
}

/// `_win32_settings`.
#[cfg(all(windows, not(openttd_dedicated)))]
pub(crate) fn win32_settings() -> SettingTable {
    crate::table::settings::WIN32_SETTINGS
}

/// `&GetCustomCurrency()`: the object of `_currency_settings`.
pub(crate) fn custom_currency() -> *mut c_void {
    let index = usize::from(Currencies::CURRENCY_CUSTOM.to_underlying());
    currency_spec(index).as_ptr().cast()
}

/// `GetSettingFromName(name, settings)`: given a name of setting, return a setting description
/// from the table.
fn get_setting_from_table(name: &[u8], settings: SettingTable) -> Option<&'static SettingDesc> {
    let mut current = settings.iter().filter(|sd| sd.save.is_currently_valid());

    /* First check all full names */
    if let Some(sd) = current.clone().find(|sd| sd.name() == name) {
        return Some(sd);
    }

    /* Then check the shortcut variant of the name. */
    let short_name_suffix = [b".", name].concat();
    current.find(|sd| sd.name().ends_with(&short_name_suffix))
}

/// `GetCompanySettingFromName`: given a name of setting, return a company setting description of
/// it.
pub(crate) fn get_company_setting_from_name(name: &[u8]) -> Option<&'static SettingDesc> {
    let name = name.strip_prefix(b"company.").unwrap_or(name);
    get_setting_from_table(name, COMPANY_SETTINGS)
}

/// `GetSettingFromName`: given a name of any setting, return any setting description of it.
pub(crate) fn get_setting_from_name(name: &[u8]) -> Option<&'static SettingDesc> {
    GENERIC_SETTING_TABLES
        .into_iter()
        .chain(PRIVATE_SETTING_TABLES)
        .chain(SECRET_SETTING_TABLES)
        .find_map(|table| get_setting_from_table(name, table))
        .or_else(|| get_company_setting_from_name(name))
}

/// `SetSettingValue(sd, value, force_newgame)`: top function to save the new value of an element
/// of the Settings struct. `force_newgame` forces the newgame settings.
fn set_int_setting_value(sd: &SettingDesc, value: i32, force_newgame: bool) -> bool {
    let s = services();
    let menu = game_mode() == GameMode::GM_MENU;
    if sd.test(SettingFlag::PerCompany) {
        let local_company = CompanyID::from_base((s.shared.local_company)());
        if crate::company_base::is_valid_id(s.company, local_company) && !menu {
            let args = CmdChangeCompanySetting {
                name: sd.name(),
                value,
            };
            return args.post(STR_NULL, CommandCallback::NONE);
        }

        sd.change_int_value(client_company(), value);
        return true;
    }

    /* If an item is company-based, we do not send it over the network
     * (if any) to change. Also *hack*hack* we update the _newgame version
     * of settings because changing a company-based setting in a game also
     * changes its defaults. At least that is the convention we have chosen */
    if sd.test(SettingFlag::NoNetworkSync) {
        if !menu {
            sd.change_int_value(object_of(settings_newgame()), value);
        }
        sd.change_int_value(object_of(get_game_settings()), value);
        return true;
    }

    if force_newgame {
        sd.change_int_value(object_of(settings_newgame()), value);
        return true;
    }

    /* send non-company-based settings over the network */
    if !networking() || network_server() {
        let args = CmdChangeSetting {
            name: sd.name(),
            value,
        };
        return args.post(STR_NULL, CommandCallback::NONE);
    }
    false
}

/// The object of the console and of a string setting: the settings for new games in the main menu
/// or when `force_newgame`, otherwise those of the current game.
fn console_object(force_newgame: bool) -> *mut c_void {
    if game_mode() == GameMode::GM_MENU || force_newgame {
        object_of(settings_newgame())
    } else {
        object_of(settings_game())
    }
}

/// `SetSettingValue(sd, value, force_newgame)`: set a setting value with a string. Strings WILL
/// NOT be synced over the network.
fn set_string_setting_value(sd: &SettingDesc, value: &[u8], force_newgame: bool) -> bool {
    native_assert!(sd.test(SettingFlag::NoNetworkSync));

    let value = if sd.mem_type() == VarTypes::SLE_VAR_STRQ && value == b"(null)" {
        &[]
    } else {
        value
    };

    sd.change_string_value(console_object(force_newgame), value.to_vec());
    true
}

/// `SetDefaultCompanySettings`: set the company settings for a new company to their default
/// values. `settings` are the company's, in its record.
pub(crate) fn set_default_company_settings(cid: CompanyID, settings: *mut CompanySettings) {
    let backup = crate::backup_type::CompanyBackup::with(cid);
    for sd in COMPANY_SETTINGS {
        sd.make_value_valid_and_write(settings.cast(), sd.get_default_value());
    }
    backup.restore();
}

/// `SyncCompanySettings`: sync all company settings in a multiplayer game. `settings` are the
/// current company's, in its record.
pub(crate) fn sync_company_settings(settings: *const CompanySettings) {
    let shared = services().shared;
    for sd in COMPANY_SETTINGS {
        let old_value = sd.read_int(settings.cast_mut().cast());
        let new_value = sd.read_int(client_company());
        /*
         * This is called from a command, and since it contains local configuration information
         * that the rest of the clients do not know about, we need to circumvent the normal ::Post
         * local command validation and immediately send the command to the server.
         */
        if old_value != new_value {
            let local_company = CompanyID::from_base((shared.local_company)());
            let args = CmdChangeCompanySetting {
                name: sd.name(),
                value: new_value,
            };
            args.send_net(STR_NULL, local_company);
        }
    }
}

/// `IConsoleSetSetting(name, value, force_newgame)`.
fn iconsole_set_setting(name: &[u8], value: &[u8], force_newgame: bool) {
    /* Company settings are not in "list_settings", so don't try to modify them. */
    let Some(sd) = get_setting_from_name(name).filter(|sd| !sd.test(SettingFlag::PerCompany))
    else {
        iconsole_print!(CC_ERROR, "'{}' is an unknown setting.", Bytes(name));
        return;
    };

    let mut success = true;
    if sd.string().is_some() {
        success = set_string_setting_value(sd, value, force_newgame);
    } else if sd.int().is_some() {
        let val = sd.parse_value(value);
        if !take_errors().is_empty() {
            iconsole_print!(
                CC_ERROR,
                "'{}' is not a valid value for this setting.",
                Bytes(value)
            );
            return;
        }
        success = set_int_setting_value(sd, val, force_newgame);
    }

    if !success {
        if network_server() {
            iconsole_print!(
                CC_ERROR,
                "This command/variable is not available during network games."
            );
        } else {
            iconsole_print!(
                CC_ERROR,
                "This command/variable is only available to a network server."
            );
        }
    }
}

/// `IConsoleGetSetting`: output value of a specific setting to the console. `force_newgame`
/// forces the newgame settings.
fn iconsole_get_setting(name: &[u8], force_newgame: bool) {
    /* Company settings are not in "list_settings", so don't try to read them. */
    let Some(sd) = get_setting_from_name(name).filter(|sd| !sd.test(SettingFlag::PerCompany))
    else {
        iconsole_print!(CC_ERROR, "'{}' is an unknown setting.", Bytes(name));
        return;
    };

    let object = console_object(force_newgame);

    if sd.string().is_some() {
        iconsole_print!(
            CC_INFO,
            "Current value for '{}' is '{}'.",
            Bytes(sd.name()),
            Bytes(&sd.read_string(object))
        );
    } else if sd.int().is_some() {
        let value = sd.format_value(object);
        let (min_val, max_val) = sd.get_range();
        let def_val = sd.get_default_value();
        iconsole_print!(
            CC_INFO,
            "Current value for '{}' is '{}' (min: {}{}, max: {}, def: {}).",
            Bytes(sd.name()),
            Bytes(&value),
            if sd.test(SettingFlag::GuiZeroIsSpecial) {
                "(0) "
            } else {
                ""
            },
            min_val,
            max_val,
            def_val
        );
    }
}

/// `IConsoleListSettings`: list all settings and their value to the console. A `prefilter` that
/// is not empty only lists settings with names that contain it.
fn iconsole_list_settings(prefilter: &[u8]) {
    iconsole_print!(CC_HELP, "All settings with their current value:");

    let tables = GENERIC_SETTING_TABLES
        .into_iter()
        .chain(PRIVATE_SETTING_TABLES)
        .chain(SECRET_SETTING_TABLES);
    for sd in tables.flatten() {
        if !sd.save.is_currently_valid() {
            continue;
        }
        if !prefilter.is_empty()
            && !sd
                .name()
                .windows(prefilter.len())
                .any(|part| part == prefilter)
        {
            continue;
        }
        let value = sd.format_value(object_of(get_game_settings()));
        iconsole_print!(CC_DEFAULT, "{} = {}", Bytes(sd.name()), Bytes(&value));
    }

    iconsole_print!(CC_HELP, "Use 'setting' command to change a value.");
}

/* The methods of the C++ descriptors (settings_internal.h). */

/// `SettingDesc::IsEditable`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_is_editable(sd: &SettingDesc, do_command: u8) -> u8 {
    u8::from(sd.is_editable(do_command != 0))
}

/// `SettingDesc::GetType`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_get_type(sd: &SettingDesc) -> SettingType {
    sd.get_type()
}

/// `IntSettingDesc::GetTitle`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_get_title(sd: &SettingDesc) -> u32 {
    sd.get_title().base()
}

/// `IntSettingDesc::GetHelp`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_get_help(sd: &SettingDesc) -> u32 {
    sd.get_help().base()
}

/// `IntSettingDesc::GetValueParams`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_get_value_params(
    sd: &SettingDesc,
    value: i32,
) -> SettingValueParams {
    let (str, number) = sd.get_value_params(value);
    SettingValueParams {
        str,
        value: number.unwrap_or(0),
        has_value: number.is_some(),
    }
}

/// `IntSettingDesc::GetDefaultValue`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_get_default_value(sd: &SettingDesc) -> i32 {
    sd.get_default_value()
}

/// `IntSettingDesc::GetRange`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_get_range(sd: &SettingDesc) -> Range {
    let (min, max) = sd.get_range();
    Range { min, max }
}

/// `IntSettingDesc::Read`.
#[expect(unsafe_code, reason = "exports the method under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_setting_read(sd: &SettingDesc, object: *const c_void) -> i32 {
    sd.read_int(object.cast_mut())
}

/// `GetSettingFromName`; null where no setting has the name.
///
/// # Safety
/// `name` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_setting_from_name(name: ByteSpan) -> *const SettingDesc {
    // SAFETY: This function's contract.
    get_setting_from_name(unsafe { name.bytes() }).map_or(std::ptr::null(), std::ptr::from_ref)
}

/// `GetFilteredSettingCollection` of the settings with `SettingFlag::Sandbox`: `append` with
/// `target` and each.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sandbox_settings(
    target: *mut c_void,
    append: extern "C" fn(*mut c_void, &SettingDesc),
) {
    for sd in GENERIC_SETTING_TABLES.into_iter().flatten() {
        if sd.test(SettingFlag::Sandbox) {
            append(target, sd);
        }
    }
}

/// `SetSettingValue(sd, value, force_newgame)` of an integer.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_int_setting(
    sd: &SettingDesc,
    value: i32,
    force_newgame: u8,
) -> u8 {
    u8::from(set_int_setting_value(sd, value, force_newgame != 0))
}

/// `SetSettingValue(sd, value, force_newgame)` of a string.
///
/// # Safety
/// `value` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_set_string_setting(
    sd: &SettingDesc,
    value: ByteSpan,
    force_newgame: u8,
) -> u8 {
    // SAFETY: This function's contract.
    let value = unsafe { value.bytes() };
    u8::from(set_string_setting_value(sd, value, force_newgame != 0))
}

/* The functions of settings_func.h. */

/// `IConsoleSetSetting` with the text of a value.
///
/// # Safety
/// `name` and `value` denote live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_iconsole_set_setting(
    name: ByteSpan,
    value: ByteSpan,
    force_newgame: u8,
) {
    // SAFETY: This function's contract.
    let (name, value) = unsafe { (name.bytes(), value.bytes()) };
    iconsole_set_setting(name, value, force_newgame != 0);
}

/// `IConsoleGetSetting`.
///
/// # Safety
/// `name` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_iconsole_get_setting(name: ByteSpan, force_newgame: u8) {
    // SAFETY: This function's contract.
    iconsole_get_setting(unsafe { name.bytes() }, force_newgame != 0);
}

/// `IConsoleListSettings`.
///
/// # Safety
/// `prefilter` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_iconsole_list_settings(prefilter: ByteSpan) {
    // SAFETY: This function's contract.
    iconsole_list_settings(unsafe { prefilter.bytes() });
}

/// `IniLoadWindowSettings`: load a `WindowDesc` from config.
///
/// # Safety
/// `grpname` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_ini_load_window_settings(
    ini: &IniLoadFile,
    grpname: ByteSpan,
    desc: *mut WindowPreferences,
) {
    // SAFETY: This function's contract.
    let grpname = unsafe { grpname.bytes() };
    ini_load_settings(ini, WINDOW_SETTINGS, grpname, desc.cast(), false);
}

/// `IniSaveWindowSettings`: save a `WindowDesc` to config.
///
/// # Safety
/// `grpname` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_ini_save_window_settings(
    ini: &mut IniLoadFile,
    grpname: ByteSpan,
    desc: *mut WindowPreferences,
) {
    // SAFETY: This function's contract.
    let grpname = unsafe { grpname.bytes() };
    ini_save_settings(ini, WINDOW_SETTINGS, grpname, desc.cast());
}

/* What settings.cpp calls for the configuration files, until it moves (#1321). */

/// The table part of `HandleSettingDescs(..., IniLoadSettings, ..., only_startup)`. The three may
/// be one file.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_setting_tables(
    generic_ini: &IniLoadFile,
    private_ini: &IniLoadFile,
    secrets_ini: &IniLoadFile,
    only_startup: u8,
) {
    handle_setting_descs(|file, table, grpname, object| {
        let ini = match file {
            File::Generic => generic_ini,
            File::Private => private_ini,
            File::Secrets => secrets_ini,
        };
        ini_load_settings(ini, table, grpname, object, only_startup != 0);
    });
}

/// The table part of `HandleSettingDescs(..., IniSaveSettings, ...)`.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_save_setting_tables(
    generic_ini: &mut IniLoadFile,
    private_ini: &mut IniLoadFile,
    secrets_ini: &mut IniLoadFile,
) {
    handle_setting_descs(|file, table, grpname, object| {
        let ini = match file {
            File::Generic => &mut *generic_ini,
            File::Private => &mut *private_ini,
            File::Secrets => &mut *secrets_ini,
        };
        ini_save_settings(ini, table, grpname, object);
    });
}

/// Remove all settings from the generic ini that are now in the private ini or the secrets ini.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_remove_private_setting_entries(generic_ini: &mut IniLoadFile) {
    for table in PRIVATE_SETTING_TABLES
        .into_iter()
        .chain(SECRET_SETTING_TABLES)
    {
        remove_entries_from_ini(generic_ini, table);
    }
}

/// `PrepareOldDiffCustom`, `IniLoadSettings` of `_old_gameopt_settings` and
/// `HandleOldDiffCustom(false)`.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_old_gameopt_settings(generic_ini: &IniLoadFile) {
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

/// Pass each error of `_settings_error_list` to `schedule`: the summary and the detailed message.
/// The list is empty afterwards.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_take_setting_errors(schedule: extern "C" fn(ByteSpan, ByteSpan)) {
    for detailed_msg in take_errors() {
        let summary_msg = get_encoded_string(STR_CONFIG_ERROR, &[]);
        schedule(summary_msg.span(), detailed_msg.span());
    }
}

/// `BoolSettingDesc::ParseSingleValue(str).value_or(false)`.
///
/// # Safety
/// `str` denotes live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_parse_bool_setting(str: ByteSpan) -> u8 {
    // SAFETY: This function's contract.
    u8::from(parse_bool(unsafe { str.bytes() }).unwrap_or(false))
}

/// `OneOfManySettingDesc::ParseSingleValue(str, many).value_or(-1)`.
///
/// # Safety
/// `str` and the `count` spans at `many` denote live bytes for this call.
#[expect(unsafe_code, reason = "exports the function under a C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_parse_one_of_many_setting(
    str: ByteSpan,
    many: *const ByteSpan,
    count: usize,
) -> u32 {
    // SAFETY: This function's contract.
    let (str, many) = unsafe { (str.bytes(), ffi_slice(many, count)) };
    // SAFETY: As above.
    let many: Vec<&[u8]> = many.iter().map(|one| unsafe { one.bytes() }).collect();
    parse_one_of_many(str, &many).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
