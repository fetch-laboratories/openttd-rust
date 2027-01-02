/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of translated strings (`strings.cpp`): the raw text of a string, and the formatter that
//! replaces the control codes in it.
//!
//! Contract: every entry holds the game-state mutex or runs on the main thread at startup. The
//! loaded language pack, the `NewGRF` texts and the game script's strings do not change while a
//! string is formatted, and no name of a company, town, station or other object does. Formatting
//! can fill the cached name of a town, a station or an industry, so no borrow of those records is
//! held over a call that formats.
pub(crate) mod glyphs;
mod number;
mod units;

pub(crate) use glyphs::MissingGlyphSearcher;
pub use glyphs::{SearchedLines, check_for_missing_glyphs};
pub use glyphs::{get_param_max_digits, get_param_max_value};
pub use units::{
    convert_display_speed_to_kmhish_speed, convert_display_speed_to_speed,
    convert_kmhish_speed_to_display_speed, convert_speed_to_display_speed,
};

use crate::base_station_base::{self, Station, Waypoint};
use crate::bitmath_func::gb;
use crate::cargo_type::{CargoType, CargoTypes, is_valid_cargo_type};
use crate::company::CompanyRef;
use crate::company_type::CompanyID;
use crate::consumer::SeparatorUsage;
use crate::control_codes::{
    SCC_ARG_INDEX, SCC_BLACK, SCC_BLUE, SCC_BUS, SCC_BYTES, SCC_CARGO_LIST, SCC_CARGO_LONG,
    SCC_CARGO_SHORT, SCC_CARGO_TINY, SCC_COLOUR, SCC_COMMA, SCC_COMPANY_NAME, SCC_COMPANY_NUM,
    SCC_CONTROL_END, SCC_CONTROL_START, SCC_CURRENCY_LONG, SCC_CURRENCY_SHORT, SCC_DATE_ISO,
    SCC_DATE_LONG, SCC_DATE_SHORT, SCC_DATE_TINY, SCC_DECIMAL, SCC_DEPOT_NAME, SCC_ENCODED,
    SCC_ENCODED_INTERNAL, SCC_ENCODED_NUMERIC, SCC_ENCODED_STRING, SCC_ENGINE_NAME, SCC_FORCE,
    SCC_GENDER_INDEX, SCC_GENDER_LIST, SCC_GROUP_NAME, SCC_HEIGHT, SCC_HEX, SCC_INDUSTRY_NAME,
    SCC_LORRY, SCC_NEWGRF_FIRST, SCC_NEWGRF_LAST, SCC_NEWGRF_PRINT_WORD_STRING_ID,
    SCC_NEWGRF_STRINL, SCC_NUM, SCC_PLANE, SCC_PLURAL_LIST, SCC_POP_COLOUR, SCC_POWER,
    SCC_POWER_TO_WEIGHT, SCC_PRESIDENT_NAME, SCC_PUSH_COLOUR, SCC_RAW_STRING_POINTER,
    SCC_RECORD_SEPARATOR, SCC_REVISION, SCC_SET_CASE, SCC_SHIP, SCC_SIGN_NAME,
    SCC_STATION_FEATURES, SCC_STATION_NAME, SCC_STRING, SCC_STRING1, SCC_STRING7, SCC_SWITCH_CASE,
    SCC_TOWN_NAME, SCC_TRAIN, SCC_UNITS_DAYS_OR_SECONDS, SCC_UNITS_MONTHS_OR_MINUTES,
    SCC_UNITS_YEARS_OR_MINUTES, SCC_UNITS_YEARS_OR_PERIODS, SCC_VEHICLE_NAME, SCC_VELOCITY,
    SCC_VOLUME_LONG, SCC_VOLUME_SHORT, SCC_WAYPOINT_NAME, SCC_WEIGHT_LONG, SCC_WEIGHT_SHORT,
    SCC_ZEROFILL_NUM,
};
use crate::currency::get_currency;
use crate::debug::{Bytes, debug};
use crate::depot_base::DepotRef;
use crate::depot_type::DepotID;
use crate::engine_type::EngineID;
use crate::error_func::{fatal_error, terminate};
use crate::game_state::GameState;
use crate::group::GroupRef;
use crate::group_type::GroupID;
use crate::industry::record::INDUSTRY_POOL;
use crate::industry_type::{IndustryID, IndustryType};
use crate::industrytype::NativeVec;
use crate::industrytype::get_industry_spec;
use crate::landscape_type::LandscapeType;
use crate::newgrf_callbacks::{CallbackID, VehicleCallbackMask};
use crate::newgrf_spritegroup::RegisterSpan;
use crate::newgrf_text::get_grf_string_ptr;
use crate::newgrf_text::text_stack::{
    get_grf_string_with_text_stack, remap_newgrf_string_control_code,
};
use crate::newgrf_text_type::GRFStringID;
use crate::raw_field::read_field;
use crate::services::{ByteSpan, shared};
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_game;
use crate::signs_base::SignRef;
use crate::signs_type::SignID;
use crate::station_type::{StationFacilities, StationFacility, StationID};
use crate::strings_func::{get_string_index, get_string_tab, make_string_id};
use crate::strings_internal::{OutOfRange, StringParameter, StringParameters};
use crate::strings_type::StringParameterData::{self, Empty, Integer, String};
use crate::strings_type::{
    SPECSTR_ANDCO_NAME, SPECSTR_COMPANY_NAME_END, SPECSTR_COMPANY_NAME_START,
    SPECSTR_PRESIDENT_NAME, SPECSTR_SILLY_NAME, SPECSTR_TOWNNAME_END, SPECSTR_TOWNNAME_START,
    StringID, StringIndexInTab, StringTab, TAB_SIZE_GAMESCRIPT,
};
use crate::table::strings::{
    STR_DEFAULT_SIGN_NAME, STR_FORMAT_BUOY_NAME, STR_FORMAT_COMPANY_NUM, STR_FORMAT_DATE_ISO,
    STR_FORMAT_DATE_TINY, STR_FORMAT_DEPOT_NAME_AIRCRAFT, STR_FORMAT_DEPOT_NAME_TRAIN,
    STR_FORMAT_GROUP_NAME, STR_FORMAT_GROUP_VEHICLE_NAME, STR_FORMAT_INDUSTRY_NAME,
    STR_FORMAT_WAYPOINT_NAME, STR_INVALID_VEHICLE, STR_JUST_NOTHING, STR_JUST_RAW_STRING,
    STR_LITERS, STR_NULL, STR_QUANTITY_N_A, STR_SV_AIRCRAFT_NAME, STR_SV_ROAD_VEHICLE_NAME,
    STR_SV_SHIP_NAME, STR_SV_STNAME_BUOY, STR_SV_TRAIN_NAME, STR_TONS, STR_TOWN_NAME,
    STR_UNDEFINED, STR_UNKNOWN_STATION,
};
use crate::timer_game_calendar::CalendarDate;
use crate::town::record::TOWN_POOL;
use crate::town_type::TownID;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::{language, town, townname, vehicle_base};
use openttd_core::string_consumer::StringConsumer;
use openttd_core::utf8;
use std::convert::Infallible;

/// `_config_language_file`: the file (name) stored in the configuration.
pub(crate) static CONFIG_LANGUAGE_FILE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// Read `_config_language_file` in place; `read` does not write `_config_language_file`.
#[expect(unsafe_code, reason = "a borrow of the module's static")]
pub(crate) fn with_config_language_file<R>(read: impl FnOnce(&[u8]) -> R) -> R {
    // SAFETY: The module's contract: accesses are serialized, and the borrow ends with `read`.
    read(unsafe { &*CONFIG_LANGUAGE_FILE.get() }.as_slice())
}

/// `_config_language_file = name`.
#[expect(unsafe_code, reason = "assigns to the module's static")]
pub(crate) fn set_config_language_file(name: &[u8]) {
    // SAFETY: The module's contract, and `name` is live for the call.
    unsafe { NativeVec::assign(CONFIG_LANGUAGE_FILE.get(), name.as_ptr(), name.len()) };
}

/// `_scan_for_gender_data`: are we scanning for the gender of the current string? (instead of
/// formatting it)
static SCAN_FOR_GENDER_DATA: GameState<bool> = GameState::new(false);
/// `use_cache` of `SCC_INDUSTRY_NAME`.
static USE_INDUSTRY_CACHE: GameState<bool> = GameState::new(true);
/// `use_cache` of `SCC_STATION_NAME`.
static USE_STATION_CACHE: GameState<bool> = GameState::new(true);
/// `use_cache` of `SCC_TOWN_NAME`.
static USE_TOWN_CACHE: GameState<bool> = GameState::new(true);

/// The value of one of the flags above.
#[expect(unsafe_code, reason = "a load of a serialized static")]
fn flag(flag: &GameState<bool>) -> bool {
    // SAFETY: The module's contract: accesses are serialized.
    unsafe { *flag.get() }
}

/// `AutoRestoreBackup(flag, value)` around `body`.
#[expect(unsafe_code, reason = "stores to a serialized static")]
fn with_flag<R>(flag: &GameState<bool>, value: bool, body: impl FnOnce() -> R) -> R {
    // SAFETY: The module's contract; neither store holds a reference.
    let backup = unsafe { flag.get().replace(value) };
    let result = body();
    // SAFETY: As above.
    unsafe { *flag.get() = backup };
    result
}

/// `StringConsumer::LogError`.
pub(crate) fn log_error(message: &str) {
    debug!(misc, 0, "{message}");
}

/// `ReadIntegerBase<T>(16)`.
fn read_hex<T: openttd_core::string_consumer::Integer>(consumer: &mut StringConsumer<'_>) -> T {
    let Ok(value) = consumer.read_integer_base(16, |message| {
        debug!(misc, 0, "{}", Bytes(&message));
        Ok::<(), Infallible>(())
    });
    value
}

/// `StringBuilder::PutUtf8`.
fn put_utf8(builder: &mut Vec<u8>, c: u32) {
    let encoded = utf8::encode(c);
    builder.extend_from_slice(&encoded.bytes[..encoded.length]);
}

/// `id + offset`, in the `uint32_t` of a `StringID`.
fn string_after(id: StringID, offset: u32) -> StringID {
    StringID::from_base(id.base().wrapping_add(offset))
}

/// `GetStringPtr`: the text of a string, with its control codes.
///
/// # Safety
/// During `'a` nothing replaces the loaded pack, the `NewGRF` texts or the game script's strings.
#[expect(
    unsafe_code,
    reason = "views of three process-wide tables, for the caller's lifetime"
)]
pub(crate) unsafe fn get_string_ptr<'a>(string: StringID) -> &'a [u8] {
    match get_string_tab(string) {
        // SAFETY: The caller's contract.
        StringTab::TEXT_TAB_GAMESCRIPT_START => unsafe {
            get_game_string_ptr(get_string_index(string))
        },
        /* 0xD0xx and 0xD4xx IDs have been converted earlier. */
        StringTab::TEXT_TAB_OLD_NEWGRF => not_reached(),
        // SAFETY: The caller's contract.
        StringTab::TEXT_TAB_NEWGRF_START => unsafe { get_grf_string_ptr(get_string_index(string)) },
        tab => {
            // SAFETY: The caller's contract.
            let langpack = unsafe { language::langpack::<'a>() };
            let start = langpack.langtab_start[usize::from(tab.to_underlying())];
            let offset = start as usize + get_string_index(string).base() as usize;
            langpack
                .strings
                .get(offset)
                .map_or(b"(undefined string)", |text| {
                    // SAFETY: The pack's strings view its own bytes, which live as long as it.
                    unsafe { text.bytes() }
                })
        }
    }
}

/// `GetGameStringPtr`: get the string pointer of a particular game string.
///
/// # Safety
/// As [`get_string_ptr`].
#[expect(unsafe_code, reason = "a view of the game script's strings")]
unsafe fn get_game_string_ptr<'a>(id: StringIndexInTab) -> &'a [u8] {
    match crate::game_text::with_current(|strings| strings.string(id).map(ByteSpan::of)) {
        // SAFETY: The caller's contract: the strings stay as they are.
        Some(text) => unsafe { text.bytes() },
        // SAFETY: As above.
        None => unsafe { get_string_ptr(STR_UNDEFINED) },
    }
}

/// `GetStringWithArgs`: get a parsed string with most special stringcodes replaced by the string
/// parameters. `case_index` is only set when [`format_string`] wants to print the string in a
/// different case; `game_script` says that the string is coming directly from a game script.
///
/// The original also catches a `std::runtime_error` of a town or special name, logs it and adds
/// `(invalid string parameter)`. Nothing throws one: a parameter's error is a `std::out_of_range`,
/// which passes to the string around this one.
#[expect(
    unsafe_code,
    reason = "reads the strings while it formats (the module's contract)"
)]
fn get_string_with_args(
    builder: &mut Vec<u8>,
    string: StringID,
    args: &mut StringParameters<'_, '_>,
    case_index: u32,
    game_script: bool,
) -> Result<(), OutOfRange> {
    if string.base() == 0 {
        return get_string_with_args(builder, STR_UNDEFINED, args, 0, false);
    }

    let index = get_string_index(string);
    let tab = get_string_tab(string);

    match tab {
        StringTab::TEXT_TAB_TOWN => {
            if (SPECSTR_TOWNNAME_START..SPECSTR_TOWNNAME_END).contains(&string) && !game_script {
                townname::generate_town_name_string(
                    builder,
                    (string.base() - SPECSTR_TOWNNAME_START.base()) as usize,
                    next_u32(args)?,
                );
                return Ok(());
            }
        }

        StringTab::TEXT_TAB_SPECIAL => {
            if !game_script && get_special_name_string(builder, string, args)? {
                return Ok(());
            }
        }

        StringTab::TEXT_TAB_OLD_CUSTOM => {
            /* Old table for custom names. This is no longer used */
            if !game_script {
                fatal_error("Incorrect conversion of custom name string.");
            }
        }

        StringTab::TEXT_TAB_GAMESCRIPT_START => {
            // SAFETY: The module's contract.
            let text = unsafe { get_game_string_ptr(index) };
            format_string(builder, text, args, case_index, true, false);
            return Ok(());
        }

        StringTab::TEXT_TAB_OLD_NEWGRF => not_reached(),

        StringTab::TEXT_TAB_NEWGRF_START => {
            // SAFETY: The module's contract.
            let text = unsafe { get_grf_string_ptr(index) };
            format_string(builder, text, args, case_index, false, false);
            return Ok(());
        }

        _ => {}
    }

    // SAFETY: The module's contract; the borrow ends with the statement.
    let langtab_num = unsafe { language::langpack() }.langtab_num[usize::from(tab.to_underlying())];
    if index.base() >= langtab_num {
        if game_script {
            return get_string_with_args(builder, STR_UNDEFINED, args, 0, false);
        }
        fatal_error(&format!(
            "String 0x{:X} is invalid. You are probably using an old version of the .lng file.\n",
            string.base()
        ));
    }

    format_string_id(builder, string, args, case_index);
    Ok(())
}

/// `FormatString(builder, GetStringPtr(string), args, case_index)`.
#[expect(
    unsafe_code,
    reason = "reads the strings while it formats (the module's contract)"
)]
fn format_string_id(
    builder: &mut Vec<u8>,
    string: StringID,
    args: &mut StringParameters<'_, '_>,
    case_index: u32,
) {
    // SAFETY: The module's contract.
    let text = unsafe { get_string_ptr(string) };
    format_string(builder, text, args, case_index, false, false);
}

/// `FormatString(builder, GetStringPtr(string), MakeParameters(args...), case_index)`.
fn format_with<const N: usize>(
    builder: &mut Vec<u8>,
    string: StringID,
    args: [StringParameterData<'_>; N],
    case_index: u32,
) {
    let mut tmp_params = args.map(StringParameter::from);
    format_string_id(
        builder,
        string,
        &mut StringParameters::new(&mut tmp_params),
        case_index,
    );
}

/// Append `GetListSeparator()`, the list separator string for the current language, to `builder`.
#[expect(unsafe_code, reason = "a borrow of the language pack")]
pub fn append_list_separator(builder: &mut Vec<u8>) {
    // SAFETY: The module's contract; the borrow ends with the copy.
    builder.extend_from_slice(&unsafe { language::langpack() }.list_separator);
}

/// `AppendStringInPlace(builder, string, args...)`: resolve the given string with the given
/// parameters and append the result to `builder`.
pub fn append_get_string<const N: usize>(
    builder: &mut Vec<u8>,
    string: StringID,
    args: [StringParameterData<'_>; N],
) {
    uncaught(append_string(builder, string, args));
}

/// `GetStringWithArgs(builder, string, MakeParameters(args...))`.
pub(crate) fn append_string<const N: usize>(
    builder: &mut Vec<u8>,
    string: StringID,
    args: [StringParameterData<'_>; N],
) -> Result<(), OutOfRange> {
    let mut tmp_params = args.map(StringParameter::from);
    get_string_with_args(
        builder,
        string,
        &mut StringParameters::new(&mut tmp_params),
        0,
        false,
    )
}

/// The result of an outermost call: nothing catches its `std::out_of_range`, so the program ends.
pub(crate) fn uncaught(result: Result<(), OutOfRange>) {
    if let Err(OutOfRange(what)) = result {
        terminate(what);
    }
}

/// `GetStringWithArgs(string, args)`: get a parsed string with most special stringcodes replaced
/// by the string parameters, which take the types that the string gives them.
#[must_use]
pub fn get_string_with_params(string: StringID, params: &mut [StringParameter<'_>]) -> Vec<u8> {
    let mut result = Vec::new();
    uncaught(get_string_with_args(
        &mut result,
        string,
        &mut StringParameters::new(params),
        0,
        false,
    ));
    result
}

/// `args.GetNextParameter<uint32_t>()`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetNextParameter's static_cast of the parameter"
)]
fn next_u32(args: &mut StringParameters<'_, '_>) -> Result<u32, OutOfRange> {
    Ok(args.get_next_parameter()? as u32)
}
/// `args.GetNextParameter<T>()` of a type over `uint16_t`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetNextParameter's static_cast of the parameter"
)]
fn next_u16(args: &mut StringParameters<'_, '_>) -> Result<u16, OutOfRange> {
    Ok(args.get_next_parameter()? as u16)
}
/// `args.GetNextParameter<T>()` of a type over `uint8_t`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetNextParameter's static_cast of the parameter"
)]
fn next_u8(args: &mut StringParameters<'_, '_>) -> Result<u8, OutOfRange> {
    Ok(args.get_next_parameter()? as u8)
}
/// `args.GetNextParameter<int64_t>()`.
fn next_i64(args: &mut StringParameters<'_, '_>) -> Result<i64, OutOfRange> {
    Ok(args.get_next_parameter()?.cast_signed())
}
/// `args.GetNextParameter<int>()`.
fn next_i32(args: &mut StringParameters<'_, '_>) -> Result<i32, OutOfRange> {
    Ok(next_u32(args)?.cast_signed())
}
/// `args.GetNextParameter<StringID>()`.
fn next_string_id(args: &mut StringParameters<'_, '_>) -> Result<StringID, OutOfRange> {
    next_u32(args).map(StringID::from_base)
}
/// `args.GetNextParameter<TimerGameCalendar::Date>()`.
fn next_date(args: &mut StringParameters<'_, '_>) -> Result<CalendarDate, OutOfRange> {
    next_i32(args).map(CalendarDate::from_base)
}

/// `SkipStringChoice`.
fn skip_string_choice(consumer: &mut StringConsumer<'_>) {
    let n = consumer.read_uint8(log_error);
    let mut len = 0;
    for _ in 0..n {
        len += usize::from(consumer.read_uint8(log_error));
    }
    consumer.read_len(len, log_error);
}

/// `ParseStringChoice`.
fn parse_string_choice(consumer: &mut StringConsumer<'_>, form: u32, builder: &mut Vec<u8>) {
    /* <NUM> {Length of each string} {each string} */
    let n = u32::from(consumer.read_uint8(log_error));
    let (mut form_pre, mut form_len, mut form_post) = (0, 0, 0);
    for i in 0..n {
        let len = usize::from(consumer.read_uint8(log_error));
        match i.cmp(&form) {
            std::cmp::Ordering::Less => form_pre += len,
            std::cmp::Ordering::Greater => form_post += len,
            std::cmp::Ordering::Equal => form_len = len,
        }
    }

    consumer.read_len(form_pre, log_error);
    builder.extend_from_slice(consumer.read_len(form_len, log_error));
    consumer.read_len(form_post, log_error);
}

/// `DecodeEncodedString`: decodes an encoded string during [`format_string`]. `game_script` is set
/// if decoding a GameScript-encoded string. This affects how string IDs are handled.
fn decode_encoded_string(
    consumer: &mut StringConsumer<'_>,
    game_script: bool,
    builder: &mut Vec<u8>,
) -> Result<(), OutOfRange> {
    let mut sub_args: Vec<StringParameter<'_>> = Vec::new();

    let id = StringIndexInTab::from_base(read_hex(consumer));
    if consumer.any_bytes_left() && !consumer.peek_utf8_if(SCC_RECORD_SEPARATOR) {
        consumer.read_all();
        builder.extend_from_slice(b"(invalid SCC_ENCODED)");
        return Ok(());
    }
    if game_script && id >= TAB_SIZE_GAMESCRIPT {
        consumer.read_all();
        builder.extend_from_slice(b"(invalid StringID)");
        return Ok(());
    }

    while consumer.any_bytes_left() {
        consumer.read_utf8_if(SCC_RECORD_SEPARATOR);
        let mut record = StringConsumer::new(
            consumer.read_until_utf8(SCC_RECORD_SEPARATOR, SeparatorUsage::KEEP_SEPARATOR),
        );

        if !record.any_bytes_left() {
            /* This is an empty parameter. */
            sub_args.push(Empty.into());
            continue;
        }

        /* Get the parameter type. */
        let parameter_type = record.read_utf8(log_error);
        match parameter_type {
            SCC_ENCODED => {
                let param: u64 = read_hex(&mut record);
                let index = match u32::try_from(param) {
                    Ok(index) if index < TAB_SIZE_GAMESCRIPT => StringIndexInTab::from_base(index),
                    _ => {
                        builder.extend_from_slice(b"(invalid sub-StringID)");
                        return Ok(());
                    }
                };
                native_assert!(!record.any_bytes_left());
                let param = make_string_id(StringTab::TEXT_TAB_GAMESCRIPT_START, index);
                sub_args.push(Integer(u64::from(param.base())).into());
            }

            SCC_ENCODED_NUMERIC => {
                let param = read_hex(&mut record);
                native_assert!(!record.any_bytes_left());
                sub_args.push(Integer(param).into());
            }

            SCC_ENCODED_STRING => sub_args.push(String(record.read_all()).into()),

            /* Unknown parameter, make it blank. */
            _ => sub_args.push(Empty.into()),
        }
    }

    let stringid = if game_script {
        make_string_id(StringTab::TEXT_TAB_GAMESCRIPT_START, id)
    } else {
        StringID::from_base(id.base())
    };
    // The original passes `true` as the case index, 1, and leaves `game_script` false.
    get_string_with_args(
        builder,
        stringid,
        &mut StringParameters::new(&mut sub_args),
        1,
        false,
    )
}

/// `IsColourSafe`: test if a string contains colour codes, and is not wrapped by push/pop codes.
/// Returns true iff the string is colour safe.
fn is_colour_safe(buffer: &[u8]) -> bool {
    let mut safety = 0;
    let mut position = 0;
    while position < buffer.len() {
        let decoded = utf8::decode(&buffer[position..]);
        position = utf8::next(buffer, position);
        // `Utf8View` gives `?` for invalid data, which is no colour code.
        if decoded.length == 0 {
            continue;
        }
        let ch = decoded.codepoint;
        if ch == SCC_PUSH_COLOUR {
            safety += 1;
        } else if ch == SCC_POP_COLOUR {
            safety -= 1;
            if safety < 0 {
                return false;
            }
        } else if ((SCC_BLUE..=SCC_BLACK).contains(&ch) || ch == SCC_COLOUR) && safety == 0 {
            return false;
        }
    }
    true
}

/// One string of [`format_string`]'s stack.
struct StrStackItem<'s> {
    consumer: StringConsumer<'s>,
    first_param_offset: usize,
    case_index: u32,
}

/// The state of one [`format_string`] call.
struct FormatState<'b, 's> {
    builder: &'b mut Vec<u8>,
    str_stack: Vec<StrStackItem<'s>>,
    next_substr_case_index: u32,
    game_script: bool,
    dry_run: bool,
}

/// `FormatString`: parse most format codes within a string and write the result to a buffer.
/// `builder` receives the final string, `str_arg` is the original string with format codes, `args`
/// are extra arguments used by various string codes, and `dry_run` is true when the args' type data
/// is not yet initialized.
fn format_string(
    builder: &mut Vec<u8>,
    str_arg: &[u8],
    args: &mut StringParameters<'_, '_>,
    orig_case_index: u32,
    game_script: bool,
    dry_run: bool,
) {
    let orig_first_param_offset = args.get_offset();
    let mut emit_automatic_push_pop = false;

    if !dry_run {
        /*
         * This function is normally called with `dry_run` false, then we call this function again
         * with `dry_run` being true. The dry run is required for the gender formatting. For the
         * gender determination we need to format a sub string to get the gender, but for that we
         * need to know as what string control code type the specific parameter is encoded. Since
         * gendered words can be before the "parameter" words, this needs to be determined before
         * the actual formatting.
         */
        let mut buffer = Vec::new();
        format_string(
            &mut buffer,
            str_arg,
            args,
            orig_case_index,
            game_script,
            true,
        );
        emit_automatic_push_pop = !is_colour_safe(&buffer);
        /* We have to restore the original offset here to to read the correct values. */
        args.set_offset(orig_first_param_offset);
    }

    if emit_automatic_push_pop {
        put_utf8(builder, SCC_PUSH_COLOUR);
    }

    let mut state = FormatState {
        builder,
        str_stack: vec![StrStackItem {
            consumer: StringConsumer::new(str_arg),
            first_param_offset: orig_first_param_offset,
            case_index: orig_case_index,
        }],
        next_substr_case_index: 0,
        game_script,
        dry_run,
    };
    loop {
        while state
            .str_stack
            .pop_if(|item| !item.consumer.any_bytes_left())
            .is_some()
        {}
        if state.str_stack.is_empty() {
            break;
        }
        if let Err(OutOfRange(what)) = state.format_next(args) {
            debug!(misc, 0, "FormatString: {what}");
            state.builder.extend_from_slice(b"(invalid parameter)");
        }
    }

    if emit_automatic_push_pop {
        put_utf8(builder, SCC_POP_COLOUR);
    }
}

impl FormatState<'_, '_> {
    /// One character or control code of the string on top of the stack, which has bytes left.
    fn format_next(&mut self, args: &mut StringParameters<'_, '_>) -> Result<(), OutOfRange> {
        let Some(item) = self.str_stack.last_mut() else {
            return Ok(());
        };
        let consumer = &mut item.consumer;
        let ref_param_offset = item.first_param_offset;
        let mut b = consumer.read_utf8(log_error);
        native_assert!(b != 0);
        if b == 0 {
            /* A NUL character should never be encountered, but for non-debug builds handle it gracefully. */
            self.builder.extend_from_slice(b"(unexpected NUL)");
            return Ok(());
        }

        if (SCC_NEWGRF_FIRST..=SCC_NEWGRF_LAST).contains(&b) {
            /* We need to pass some stuff as it might be modified. */
            b = remap_newgrf_string_control_code(b, consumer);
            if b == 0 {
                return Ok(());
            }
        }

        if !(SCC_CONTROL_START..=SCC_CONTROL_END).contains(&b) {
            put_utf8(self.builder, b);
            return Ok(());
        }

        args.set_type_of_next_parameter(b);
        match b {
            SCC_ENCODED | SCC_ENCODED_INTERNAL => {
                decode_encoded_string(consumer, b == SCC_ENCODED, self.builder)?;
            }

            SCC_NEWGRF_STRINL => {
                let substr = StringID::from_base(consumer.read_utf8_or(STR_NULL.base(), log_error));
                self.push_string(substr, args.get_offset());
            }

            SCC_NEWGRF_PRINT_WORD_STRING_ID => {
                let substr = next_string_id(args)?;
                self.push_string(substr, args.get_offset());
            }

            SCC_GENDER_LIST | SCC_GENDER_INDEX | SCC_PLURAL_LIST => self.format_choice(b, args),

            // Move argument pointer
            SCC_ARG_INDEX => {
                args.set_offset(ref_param_offset + usize::from(consumer.read_uint8(log_error)));
            }

            // {SET_CASE}
            SCC_SET_CASE => {
                /* This is a pseudo command, it's outputted when someone does {STRING.ack}
                 * The modifier is added to all subsequent GetStringWithArgs that accept the modifier. */
                self.next_substr_case_index = u32::from(consumer.read_uint8(log_error));
            }

            // {Used to implement case switching}
            SCC_SWITCH_CASE => self.push_case(),

            // {REV}
            SCC_REVISION => self
                .builder
                .extend_from_slice(crate::rev::revision(shared()).revision()),

            // {RAW_STRING}
            SCC_RAW_STRING_POINTER => {
                let text = args.get_next_parameter_string()?;
                format_string(self.builder, text, args, 0, false, false);
            }

            // {STRING}, {STRING1..7}
            SCC_STRING | SCC_STRING1..=SCC_STRING7 => self.format_sub_string(b, args)?,

            // {CARGO_LIST}
            SCC_CARGO_LIST => self.format_cargo_list(args)?,

            // {DATE_SHORT}
            SCC_DATE_SHORT => {
                number::format_month_and_year(
                    self.builder,
                    next_date(args)?,
                    self.next_substr_case_index,
                );
                self.next_substr_case_index = 0;
            }

            // {DATE_LONG}
            SCC_DATE_LONG => {
                number::format_ymd_string(
                    self.builder,
                    next_date(args)?,
                    self.next_substr_case_index,
                );
                self.next_substr_case_index = 0;
            }

            // {INDUSTRY}
            SCC_INDUSTRY_NAME => self.format_industry_name(args)?,

            _ => format_value(self.builder, b, args)?,
        }
        Ok(())
    }

    /// The codes that choose a text by gender or plural form, and the one that gives a gender.
    fn format_choice(&mut self, b: u32, args: &mut StringParameters<'_, '_>) {
        let Some(item) = self.str_stack.last_mut() else {
            return;
        };
        let consumer = &mut item.consumer;
        let ref_param_offset = item.first_param_offset;
        match b {
            // {G 0 Der Die Das}
            SCC_GENDER_LIST => {
                /* First read the meta data from the language file. */
                let offset = ref_param_offset + usize::from(consumer.read_uint8(log_error));
                let mut gender = 0;
                if offset >= args.get_num_parameters() {
                    /* The offset may come from an external NewGRF, and be invalid. */
                    self.builder
                        .extend_from_slice(b"(invalid GENDER parameter)");
                } else if !self.dry_run && args.get_type_at_offset(offset) != 0 {
                    gender = gender_of_parameter(args, offset);
                }
                parse_string_choice(consumer, u32::from(gender), self.builder);
            }

            /* This sets up the gender for the string.
             * We just ignore this one. It's used in {G 0 Der Die Das} to determine the case. */
            // {GENDER 0}
            SCC_GENDER_INDEX => {
                let gender = consumer.read_uint8(log_error);
                if flag(&SCAN_FOR_GENDER_DATA) {
                    put_utf8(self.builder, SCC_GENDER_INDEX);
                    self.builder.push(gender);
                }
            }

            // {P}
            _ => {
                let plural_form = consumer.read_uint8(log_error); // contains the plural form for this string
                let offset = ref_param_offset + usize::from(consumer.read_uint8(log_error));
                /* The offset may come from an external NewGRF, and be invalid. */
                if offset < args.get_num_parameters()
                    && let Integer(v) = args.get_param(offset)
                {
                    // `v` is the number that determines plural.
                    parse_string_choice(
                        consumer,
                        number::determine_plural_form(v.cast_signed(), u32::from(plural_form)),
                        self.builder,
                    );
                } else {
                    skip_string_choice(consumer);
                    self.builder
                        .extend_from_slice(b"(invalid PLURAL parameter)");
                }
            }
        }
    }

    /// `{SWITCH_CASE}`: go on with the text of this string's case.
    fn push_case(&mut self) {
        let Some(item) = self.str_stack.last_mut() else {
            return;
        };
        let consumer = &mut item.consumer;
        let case_index = item.case_index;
        let first_param_offset = item.first_param_offset;
        /* <0x9E> <NUM CASES> <CASE1> <LEN1> <STRING1> <CASE2> <LEN2> <STRING2> <CASE3> <LEN3> <STRING3> <LENDEFAULT> <STRINGDEFAULT>
         * Each LEN is printed using 2 bytes in little endian order. */
        let num = consumer.read_uint8(log_error);
        let mut found = None;
        for _ in 0..num {
            let index = consumer.read_uint8(log_error);
            let len = consumer.read_uint16_le(log_error);
            let case_str = consumer.read_len(usize::from(len), log_error);
            if u32::from(index) == case_index {
                /* Found the case */
                found = Some(case_str);
            }
        }
        let default_len = consumer.read_uint16_le(log_error);
        let default_str = consumer.read_len(usize::from(default_len), log_error);
        self.str_stack.push(StrStackItem {
            consumer: StringConsumer::new(found.unwrap_or(default_str)),
            first_param_offset,
            case_index,
        });
    }

    /// `{STRING}` and `{STRING1}` to `{STRING7}`.
    fn format_sub_string(
        &mut self,
        b: u32,
        args: &mut StringParameters<'_, '_>,
    ) -> Result<(), OutOfRange> {
        let string_id = next_string_id(args)?;
        if self.game_script && get_string_tab(string_id) != StringTab::TEXT_TAB_GAMESCRIPT_START {
            return Ok(());
        }
        let size = if b == SCC_STRING {
            /* It's prohibited for the included string to consume any arguments. */
            0
        } else {
            /* Strings that consume arguments */
            (b - SCC_STRING1 + 1) as usize
        };
        if size > args.get_data_left() {
            self.builder
                .extend_from_slice(b"(consumed too many parameters)");
        } else {
            let sub_size = if self.game_script {
                args.get_data_left()
            } else {
                size
            };
            get_string_with_args(
                self.builder,
                string_id,
                &mut args.next_parameters(sub_size),
                self.next_substr_case_index,
                self.game_script,
            )?;
            args.advance_offset(size);
        }
        self.next_substr_case_index = 0;
        Ok(())
    }

    /// `{CARGO_LIST}`.
    fn format_cargo_list(&mut self, args: &mut StringParameters<'_, '_>) -> Result<(), OutOfRange> {
        let cmask = CargoTypes::from_base(args.get_next_parameter()?);
        let mut first = true;

        for cs in crate::cargo_registry::iterate_sorted_cargo_specs() {
            if !cmask.has_bit(cs.index()) {
                continue;
            }

            if first {
                first = false;
            } else {
                /* Add a comma if this is not the first item */
                append_list_separator(self.builder);
            }

            get_string_with_args(
                self.builder,
                cs.name(),
                args,
                self.next_substr_case_index,
                self.game_script,
            )?;
        }

        /* If first is still true then no cargo is accepted */
        if first {
            get_string_with_args(
                self.builder,
                STR_JUST_NOTHING,
                args,
                self.next_substr_case_index,
                self.game_script,
            )?;
        }

        self.next_substr_case_index = 0;
        Ok(())
    }

    /// `{INDUSTRY}`.
    #[expect(
        unsafe_code,
        reason = "reads the strings while it formats (the module's contract)"
    )]
    fn format_industry_name(
        &mut self,
        args: &mut StringParameters<'_, '_>,
    ) -> Result<(), OutOfRange> {
        let index = IndustryID::from_base(next_u16(args)?);
        let Some(i) = INDUSTRY_POOL.get_if_valid(index) else {
            return Ok(());
        };

        let indspec = crate::industry::spec_of(i);
        let name = StringID::from_base(read_field!(indspec, name));
        if flag(&SCAN_FOR_GENDER_DATA) {
            /* Gender is defined by the industry type.
             * STR_FORMAT_INDUSTRY_NAME may have the town first, so it would result in the gender of the town name */
            format_with(self.builder, name, [], self.next_substr_case_index);
        } else if flag(&USE_INDUSTRY_CACHE) {
            // Use cached version if first call
            with_flag(&USE_INDUSTRY_CACHE, false, || {
                // SAFETY: A live industry, and the view is copied at once.
                self.builder.extend_from_slice(unsafe {
                    crate::industry::record::get_cached_name(i).bytes()
                });
            });
        } else {
            /* First print the town name and the industry type name. */
            let town = crate::industry::town_index(i);
            format_with(
                self.builder,
                STR_FORMAT_INDUSTRY_NAME,
                [
                    Integer(u64::from(town.base())),
                    Integer(u64::from(name.base())),
                ],
                self.next_substr_case_index,
            );
        }
        self.next_substr_case_index = 0;
        Ok(())
    }

    /// Go on with the text of `substr`, whose first parameter is at `offset`.
    #[expect(
        unsafe_code,
        reason = "reads the strings while it formats (the module's contract)"
    )]
    fn push_string(&mut self, substr: StringID, offset: usize) {
        self.str_stack.push(StrStackItem {
            // SAFETY: The module's contract.
            consumer: StringConsumer::new(unsafe { get_string_ptr(substr) }),
            first_param_offset: offset,
            case_index: self.next_substr_case_index,
        });
        self.next_substr_case_index = 0;
    }
}

/// The gender of the parameter at `offset`, whose type the dry run has set: zero without one.
fn gender_of_parameter(args: &mut StringParameters<'_, '_>, offset: usize) -> u8 {
    /* Now we need to figure out what text to resolve, i.e.
     * what do we need to draw? So get the actual raw string
     * first using the control code to get said string. */
    let input = utf8::encode(args.get_type_at_offset(offset));

    let mut buffer = Vec::new();
    with_flag(&SCAN_FOR_GENDER_DATA, true, || {
        format_string(
            &mut buffer,
            &input.bytes[..input.length],
            &mut args.get_remaining_parameters(offset),
            0,
            false,
            false,
        );
    });

    /* The gender is stored at the start of the formatted string.
     * Does this string have a gender, if so, set it. */
    let mut gender_consumer = StringConsumer::new(&buffer);
    if gender_consumer.read_utf8_if(SCC_GENDER_INDEX) {
        gender_consumer.read_uint8(log_error)
    } else {
        0
    }
}

/// The codes of `FormatString` that print one value, whose text the case does not change.
fn format_value(
    builder: &mut Vec<u8>,
    b: u32,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    match b {
        // {COMMA}
        SCC_COMMA => number::format_comma_number(builder, next_i64(args)?),

        // {DECIMAL}
        SCC_DECIMAL => {
            let number = next_i64(args)?;
            let digits = next_i32(args)?;
            number::format_decimal(builder, number, digits);
        }

        // {NUM}
        SCC_NUM => number::format_no_comma_number(builder, next_i64(args)?),

        // {ZEROFILL_NUM}
        SCC_ZEROFILL_NUM => {
            let num = next_i64(args)?;
            number::format_zerofill_number(builder, num, next_i32(args)?);
        }

        // {HEX}
        SCC_HEX => number::format_hex_number(builder, args.get_next_parameter()?),

        // {BYTES}
        SCC_BYTES => number::format_bytes(builder, next_i64(args)?),

        SCC_CARGO_TINY | SCC_CARGO_SHORT | SCC_CARGO_LONG => format_cargo(builder, b, args)?,

        // {CURRENCY_SHORT}
        SCC_CURRENCY_SHORT => {
            number::format_generic_currency(builder, get_currency(), next_i64(args)?, true);
        }

        // {CURRENCY_LONG}
        SCC_CURRENCY_LONG => {
            number::format_generic_currency(builder, get_currency(), next_i64(args)?, false);
        }

        // {DATE_TINY}
        SCC_DATE_TINY => {
            number::format_tiny_or_iso_date(builder, next_date(args)?, STR_FORMAT_DATE_TINY);
        }

        // {DATE_ISO}
        SCC_DATE_ISO => {
            number::format_tiny_or_iso_date(builder, next_date(args)?, STR_FORMAT_DATE_ISO);
        }

        SCC_FORCE
        | SCC_HEIGHT
        | SCC_POWER
        | SCC_POWER_TO_WEIGHT
        | SCC_VELOCITY
        | SCC_VOLUME_SHORT
        | SCC_VOLUME_LONG
        | SCC_WEIGHT_SHORT
        | SCC_WEIGHT_LONG
        | SCC_UNITS_DAYS_OR_SECONDS
        | SCC_UNITS_MONTHS_OR_MINUTES
        | SCC_UNITS_YEARS_OR_PERIODS
        | SCC_UNITS_YEARS_OR_MINUTES => units::format_units(builder, b, next_i64(args)?),

        // {STATIONFEATURES}
        SCC_STATION_FEATURES => {
            station_get_special_string(builder, StationFacilities::from_base(next_u8(args)?));
        }

        // {COLOUR}
        SCC_COLOUR => {
            let scc = SCC_BLUE + u32::from(next_u8(args)?);
            if (SCC_BLUE..SCC_COLOUR).contains(&scc) {
                put_utf8(builder, scc);
            }
        }

        _ => return format_name(builder, b, args),
    }
    Ok(())
}

/// The codes of `FormatString` that print an amount of a cargo.
fn format_cargo(
    builder: &mut Vec<u8>,
    b: u32,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    /* Layout:
     * param 1: cargo type
     * param 2: cargo count */
    let cargo = CargoType::from_base(next_u8(args)?);
    let amount = next_i64(args)?;

    // `CargoSpec::GetArraySize()`.
    if cargo >= CargoType::NUM_CARGO {
        if b == SCC_CARGO_LONG && !is_valid_cargo_type(cargo) {
            return append_string(builder, STR_QUANTITY_N_A, []);
        }
        builder.extend_from_slice(b"(invalid cargo type)");
        return Ok(());
    }
    let cs = crate::cargotype::cargo_spec_get(cargo);

    match b {
        // {CARGO_TINY}
        SCC_CARGO_TINY => {
            /* Tiny description of cargotypes. */
            let amount = match cs.units_volume() {
                STR_TONS => units::units_weight().c.to_display(amount, true),
                STR_LITERS => units::units_volume().c.to_display(amount, true),
                _ => amount,
            };

            number::format_comma_number(builder, amount);
        }

        // {CARGO_SHORT}
        SCC_CARGO_SHORT => {
            /* Short description of cargotypes. */
            match cs.units_volume() {
                STR_TONS => units::units_weight().format_long(builder, amount),
                STR_LITERS => units::units_volume().format_long(builder, amount),
                cargo_str => {
                    append_string(builder, cargo_str, [Integer(amount.cast_unsigned())])?;
                }
            }
        }

        // {CARGO_LONG}
        _ => append_string(builder, cs.quantifier(), [Integer(amount.cast_unsigned())])?,
    }
    Ok(())
}

/// `GetStringWithArgs(builder, STR_JUST_RAW_STRING, MakeParameters(name))` of a name that a live
/// record holds.
#[expect(
    unsafe_code,
    reason = "a name that stays while it is formatted (the module's contract)"
)]
fn append_raw_string(builder: &mut Vec<u8>, name: ByteSpan) -> Result<(), OutOfRange> {
    // SAFETY: The module's contract: no name changes while a string is formatted.
    append_string(
        builder,
        STR_JUST_RAW_STRING,
        [String(unsafe { name.bytes() })],
    )
}

/// The codes of `FormatString` that print the name of an object, and any code without a meaning
/// here, which is printed as it is.
fn format_name(
    builder: &mut Vec<u8>,
    b: u32,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    let shared = shared();
    match b {
        // {COMPANY}
        SCC_COMPANY_NAME => {
            let company = CompanyID::from_base(next_u8(args)?);
            let Some(c) = CompanyRef::get_if_valid(shared, company) else {
                return Ok(());
            };

            if c.name().size != 0 {
                append_raw_string(builder, c.name())
            } else {
                append_string(builder, c.name_1(), [Integer(u64::from(c.name_2()))])
            }
        }

        // {COMPANY_NUM}
        SCC_COMPANY_NUM => {
            let company = CompanyID::from_base(next_u8(args)?);

            /* Nothing is added for AI or inactive companies */
            if crate::company_base::is_valid_human_id(shared, company) {
                append_string(
                    builder,
                    STR_FORMAT_COMPANY_NUM,
                    [Integer(u64::from(company.base()) + 1)],
                )?;
            }
            Ok(())
        }

        // {DEPOT}
        SCC_DEPOT_NAME => format_depot_name(builder, args),

        // {ENGINE}
        SCC_ENGINE_NAME => format_engine_name(builder, next_i64(args)?),

        // {GROUP}
        SCC_GROUP_NAME => {
            let Some(g) = GroupRef::get_if_valid(GroupID::from_base(next_u16(args)?)) else {
                return Ok(());
            };

            if g.name().size != 0 {
                append_raw_string(builder, g.name())
            } else {
                append_string(
                    builder,
                    STR_FORMAT_GROUP_NAME,
                    [Integer(u64::from(g.number()))],
                )
            }
        }

        // {PRESIDENT_NAME}
        SCC_PRESIDENT_NAME => {
            let company = CompanyID::from_base(next_u8(args)?);
            let Some(c) = CompanyRef::get_if_valid(shared, company) else {
                return Ok(());
            };

            if c.president_name().size != 0 {
                append_raw_string(builder, c.president_name())
            } else {
                append_string(
                    builder,
                    c.president_name_1(),
                    [Integer(u64::from(c.president_name_2()))],
                )
            }
        }

        // {STATION}
        SCC_STATION_NAME => format_station_name(builder, args),

        // {TOWN}
        SCC_TOWN_NAME => format_town_name(builder, args),

        // {WAYPOINT}
        SCC_WAYPOINT_NAME => format_waypoint_name(builder, args),

        // {VEHICLE}
        SCC_VEHICLE_NAME => format_vehicle_name(builder, args),

        // {SIGN}
        SCC_SIGN_NAME => {
            let Some(si) = SignRef::get_if_valid(SignID::from_base(next_u16(args)?)) else {
                return Ok(());
            };

            if si.name().size != 0 {
                append_raw_string(builder, si.name())
            } else {
                append_string(builder, STR_DEFAULT_SIGN_NAME, [])
            }
        }

        _ => {
            put_utf8(builder, b);
            Ok(())
        }
    }
}

/// `{STATION}`.
#[expect(
    unsafe_code,
    reason = "reads live records of the pools (the module's contract)"
)]
fn format_station_name(
    builder: &mut Vec<u8>,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    let shared = shared();
    let sid = StationID::from_base(next_u16(args)?);
    let st = Station::get_if_valid(shared, sid);

    if st.is_null() {
        /* The station doesn't exist anymore. The only place where we might
         * be "drawing" an invalid station is in the case of cargo that is
         * in transit. */
        return append_string(builder, STR_UNKNOWN_STATION, []);
    }

    if flag(&USE_STATION_CACHE) {
        // Use cached version if first call
        with_flag(&USE_STATION_CACHE, false, || {
            // SAFETY: A live station, and the view is copied at once.
            builder.extend_from_slice(unsafe { base_station_base::get_cached_name(st).bytes() });
        });
        Ok(())
    } else if !base_station_base::is_name_empty(st) {
        append_raw_string(builder, base_station_base::custom_name(st))
    } else {
        let mut string_id = base_station_base::string_id(st);
        if base_station_base::indtype(st) != IndustryType::IT_INVALID {
            /* Special case where the industry provides the name for the station */
            let indsp = get_industry_spec(base_station_base::indtype(st));
            let station_name = StringID::from_base(read_field!(indsp, station_name));

            /* Industry GRFs can change which might remove the station name and
             * thus cause very strange things. Here we check for that before we
             * actually set the station name. */
            if station_name != STR_NULL && station_name != STR_UNDEFINED {
                string_id = station_name;
            }
        }

        let town = town::record::index(base_station_base::town(st));
        append_string(
            builder,
            string_id,
            [
                Integer(u64::from(STR_TOWN_NAME.base())),
                Integer(u64::from(town.base())),
                Integer(u64::from(base_station_base::index(st).base())),
            ],
        )
    }
}

/// `{TOWN}`.
#[expect(
    unsafe_code,
    reason = "reads live records of the pools (the module's contract)"
)]
fn format_town_name(
    builder: &mut Vec<u8>,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    let index = TownID::from_base(next_u16(args)?);
    let Some(t) = TOWN_POOL.get_if_valid(index) else {
        return Ok(());
    };

    if flag(&USE_TOWN_CACHE) {
        // Use cached version if first call
        with_flag(&USE_TOWN_CACHE, false, || {
            // SAFETY: A live town, and the view is copied at once.
            builder.extend_from_slice(unsafe { town::record::get_cached_name(t).bytes() });
        });
        Ok(())
    } else {
        // SAFETY: A live town.
        let name = unsafe { town::names::town_name(t) };
        if name.size != 0 {
            append_raw_string(builder, name)
        } else {
            // SAFETY: As above.
            unsafe { town::names::append_town_name_of(builder, t) }
        }
    }
}

/// `{WAYPOINT}`.
fn format_waypoint_name(
    builder: &mut Vec<u8>,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    let shared = shared();
    let wp = Waypoint::get_if_valid(shared, StationID::from_base(next_u16(args)?));
    if wp.is_null() {
        return Ok(());
    }

    if !base_station_base::is_name_empty(wp) {
        return append_raw_string(builder, base_station_base::custom_name(wp));
    }

    let town_cn = base_station_base::town_cn(wp);
    let mut string_id = if base_station_base::string_id(wp) == STR_SV_STNAME_BUOY {
        STR_FORMAT_BUOY_NAME
    } else {
        STR_FORMAT_WAYPOINT_NAME
    };
    if town_cn != 0 {
        string_id = string_after(string_id, 1);
    }
    append_default_name(builder, string_id, base_station_base::town(wp), town_cn)
}

/// `{VEHICLE}`.
fn format_vehicle_name(
    builder: &mut Vec<u8>,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    let shared = shared();
    let index = VehicleID::from_base(next_u32(args)?);
    let vehicles = shared.vehicles().scheduler().pool();
    let Some(v) = vehicle_base::get_if_valid(vehicles, index) else {
        return Ok(());
    };

    let unitnumber = Integer(u64::from(v.unitnumber()));
    if v.name().size != 0 {
        append_raw_string(builder, v.name())
    } else if v.group_id() != GroupID::DEFAULT_GROUP {
        /* The vehicle has no name, but is member of a group, so print group name */
        append_string(
            builder,
            STR_FORMAT_GROUP_VEHICLE_NAME,
            [Integer(u64::from(v.group_id().base())), unitnumber],
        )
    } else {
        let string_id = match v.r#type() {
            VehicleType::VEH_TRAIN => STR_SV_TRAIN_NAME,
            VehicleType::VEH_ROAD => STR_SV_ROAD_VEHICLE_NAME,
            VehicleType::VEH_SHIP => STR_SV_SHIP_NAME,
            VehicleType::VEH_AIRCRAFT => STR_SV_AIRCRAFT_NAME,
            _ => STR_INVALID_VEHICLE,
        };

        append_string(builder, string_id, [unitnumber])
    }
}

/// `{DEPOT}`.
fn format_depot_name(
    builder: &mut Vec<u8>,
    args: &mut StringParameters<'_, '_>,
) -> Result<(), OutOfRange> {
    let vt = VehicleType::from_underlying(next_u8(args)?);
    if vt == VehicleType::VEH_AIRCRAFT {
        return append_string(
            builder,
            STR_FORMAT_DEPOT_NAME_AIRCRAFT,
            [Integer(u64::from(next_u16(args)?))],
        );
    }

    let d = DepotRef::get(DepotID::from_base(next_u16(args)?));
    if d.name().size != 0 {
        return append_raw_string(builder, d.name());
    }

    let string_id = string_after(
        STR_FORMAT_DEPOT_NAME_TRAIN,
        2 * u32::from(vt.to_underlying()) + u32::from(d.town_cn() != 0),
    );
    append_default_name(builder, string_id, d.town(), d.town_cn())
}

/// `GetStringWithArgs(builder, string, MakeParameters(town->index, town_cn + 1))`: the default name
/// of a depot or a waypoint.
fn append_default_name(
    builder: &mut Vec<u8>,
    string: StringID,
    town: *const town::Town,
    town_cn: u16,
) -> Result<(), OutOfRange> {
    append_string(
        builder,
        string,
        [
            Integer(u64::from(town::record::index(town).base())),
            Integer(u64::from(town_cn) + 1),
        ],
    )
}

/// `{ENGINE}`: the engine is the low half of `arg`, and the high half is the first parameter of its
/// name callback.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's casts of the packed argument to EngineID and uint32_t, and of a register to GRFStringID"
)]
fn format_engine_name(builder: &mut Vec<u8>, arg: i64) -> Result<(), OutOfRange> {
    let shared = shared();
    let vehicles = shared.vehicles();
    let Some(e) =
        crate::engine_capabilities::get_if_valid(vehicles, EngineID::from_base(arg as u16))
    else {
        return Ok(());
    };

    let name = e.name();
    if !name.is_empty() && crate::engine::is_enabled(e) {
        return append_string(builder, STR_JUST_RAW_STRING, [String(&name)]);
    }

    if e.info().callback_mask().test(VehicleCallbackMask::Name) {
        let mut regs100 = [0; 16];
        let callback = crate::newgrf_vehicle::get_vehicle_callback(
            vehicles.newgrf(),
            CallbackID::CBID_VEHICLE_NAME,
            (arg >> 32) as u32,
            0,
            e.index(),
            None,
            RegisterSpan::from(&mut regs100[..]),
        );
        /* Not calling ErrorUnknownCallbackResult due to being inside string processing. */
        let text = if callback == 0x40F {
            Some((GRFStringID::from_base(regs100[0] as u32), &regs100[1..]))
        } else if callback < 0x400 {
            Some((
                GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(callback),
                &regs100[..],
            ))
        } else {
            None
        };
        if let Some((grfstringid, textstack)) = text {
            let grffile = e.get_grf(shared);
            native_assert!(grffile.is_some());
            let grffile = grffile.expect("a name callback answers only for an engine of a NewGRF");
            builder.extend_from_slice(&get_grf_string_with_text_stack(
                grffile,
                grfstringid,
                textstack,
            ));
            return Ok(());
        }
    }

    append_string(builder, e.info().string_id(), [])
}

/// `StationGetSpecialString`.
fn station_get_special_string(builder: &mut Vec<u8>, x: StationFacilities) {
    for (facility, scc) in [
        (StationFacility::Train, SCC_TRAIN),
        (StationFacility::TruckStop, SCC_LORRY),
        (StationFacility::BusStop, SCC_BUS),
        (StationFacility::Dock, SCC_SHIP),
        (StationFacility::Airport, SCC_PLANE),
    ] {
        if x.test(facility) {
            put_utf8(builder, scc);
        }
    }
}

/// `_silly_company_names`.
const SILLY_COMPANY_NAMES: [&str; 13] = [
    "Bloggs Brothers",
    "Tiny Transport Ltd.",
    "Express Travel",
    "Comfy-Coach & Co.",
    "Crush & Bump Ltd.",
    "Broken & Late Ltd.",
    "Sam Speedy & Son",
    "Supersonic Travel",
    "Mike's Motors",
    "Lightning International",
    "Pannik & Loozit Ltd.",
    "Inter-City Transport",
    "Getout & Pushit Ltd.",
];

/// `_surname_list`.
const SURNAME_LIST: [&str; 29] = [
    "Adams",
    "Allan",
    "Baker",
    "Bigwig",
    "Black",
    "Bloggs",
    "Brown",
    "Campbell",
    "Gordon",
    "Hamilton",
    "Hawthorn",
    "Higgins",
    "Green",
    "Gribble",
    "Jones",
    "McAlpine",
    "MacDonald",
    "McIntosh",
    "Muir",
    "Murphy",
    "Nelson",
    "O'Donnell",
    "Parker",
    "Phillips",
    "Pilkington",
    "Quigley",
    "Sharkey",
    "Thomson",
    "Watkins",
];

/// `_silly_surname_list`.
const SILLY_SURNAME_LIST: [&str; 12] = [
    "Grumpy", "Dozy", "Speedy", "Nosey", "Dribble", "Mushroom", "Cabbage", "Sniffle", "Fishy",
    "Swindle", "Sneaky", "Nutkins",
];

/// `_initial_name_letters`.
const INITIAL_NAME_LETTERS: &[u8; 19] = b"ABCDEFGHIJKLMNPRSTW";

/// `GetSurnameOptions`.
fn get_surname_options() -> &'static [&'static str] {
    if settings_game().game_creation.landscape.get() == LandscapeType::Toyland {
        return &SILLY_SURNAME_LIST;
    }
    &SURNAME_LIST
}

/// `options[options.size() * GB(seed, shift, 8) >> 8]`'s index.
fn seed_index(options: usize, seed: u32, shift: u8) -> usize {
    (options * gb(seed, shift, 8) as usize) >> 8
}

/// `GetSurname`: get the surname of the president with the given seed.
fn get_surname(seed: u32) -> &'static str {
    let surname_options = get_surname_options();
    surname_options[seed_index(surname_options.len(), seed, 16)]
}

/// `GenAndCoName`.
fn gen_and_co_name(builder: &mut Vec<u8>, seed: u32) {
    builder.extend_from_slice(get_surname(seed).as_bytes());
    builder.extend_from_slice(b" & Co.");
}

/// `GenPresidentName`.
fn gen_president_name(builder: &mut Vec<u8>, seed: u32) {
    builder.push(INITIAL_NAME_LETTERS[seed_index(INITIAL_NAME_LETTERS.len(), seed, 0)]);
    builder.extend_from_slice(b". ");

    /* The second initial is optional. */
    let index = seed_index(INITIAL_NAME_LETTERS.len() + 35, seed, 8);
    if let Some(&letter) = INITIAL_NAME_LETTERS.get(index) {
        builder.push(letter);
        builder.extend_from_slice(b". ");
    }

    builder.extend_from_slice(get_surname(seed).as_bytes());
}

/// `GetSpecialNameString`: whether `string` is a special name, which is then added to `builder`.
fn get_special_name_string(
    builder: &mut Vec<u8>,
    string: StringID,
    args: &mut StringParameters<'_, '_>,
) -> Result<bool, OutOfRange> {
    match string {
        // Not used in new companies, but retained for old-loader savegames
        SPECSTR_SILLY_NAME => {
            let name = usize::from(next_u16(args)?).min(SILLY_COMPANY_NAMES.len() - 1);
            builder.extend_from_slice(SILLY_COMPANY_NAMES[name].as_bytes());
            return Ok(true);
        }

        // used for Foobar & Co company names
        SPECSTR_ANDCO_NAME => {
            gen_and_co_name(builder, next_u32(args)?);
            return Ok(true);
        }

        // President name
        SPECSTR_PRESIDENT_NAME => {
            gen_president_name(builder, next_u32(args)?);
            return Ok(true);
        }

        _ => {}
    }

    /* TownName Transport company names, with the appropriate town name. */
    if (SPECSTR_COMPANY_NAME_START..SPECSTR_COMPANY_NAME_END).contains(&string) {
        townname::generate_town_name_string(
            builder,
            (string.base() - SPECSTR_COMPANY_NAME_START.base()) as usize,
            next_u32(args)?,
        );
        builder.extend_from_slice(b" Transport");
        return Ok(true);
    }

    Ok(false)
}

/// `GetStringWithArgs` for C++: append the string to `result`, a `std::string`, and leave in each
/// parameter the type that the string gave it.
///
/// # Safety
/// `params` addresses `count` aligned, initialized descriptors that nothing else accesses during
/// the call, each with a tag of 0, 1 or 2 and, with tag 2, readable bytes; a zero count permits
/// null. `result` is a live `std::string` that no parameter views.
#[expect(
    unsafe_code,
    reason = "an export over the caller's parameters and result"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_string_with_args(
    string: u32,
    params: *mut crate::encoded::Descriptor,
    count: usize,
    result: *mut std::ffi::c_void,
) {
    // SAFETY: This function's contract, which is `StringParameter`'s, a transparent descriptor.
    let params =
        unsafe { crate::services::ffi_slice_mut(params.cast::<StringParameter<'_>>(), count) };
    let text = get_string_with_params(StringID::from_base(string), params);
    // SAFETY: This function's contract.
    unsafe { crate::string_services::append(result, &text) };
}

/// `GetStringPtr` for C++: a view until the strings are next replaced.
#[expect(unsafe_code, reason = "an export of a view of the strings")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_string_ptr(string: u32) -> ByteSpan {
    // SAFETY: The borrow ends here, and C++ reads the view before the strings change.
    ByteSpan::of(unsafe { get_string_ptr(StringID::from_base(string)) })
}

#[cfg(test)]
mod tests {
    use super::{SCC_COMMA, SCC_ZEROFILL_NUM, append_string};
    use crate::language::testing::{code, install_strings};
    use crate::strings_func::get_string;
    use crate::strings_type::StringParameterData::Integer;
    use crate::strings_type::{SPECSTR_COMPANY_NAME_START, SPECSTR_TOWNNAME_START, StringID};
    use crate::table::strings::STR_JUST_NOTHING;

    /// Generated names go behind the text that is there, which no generator reads: names of the
    /// first and the last generator, and a Finnish one whose suffix depends on its own vowels. The
    /// expected names are the pinned generators'.
    #[test]
    fn generated_names_are_added_behind_the_text() {
        let prefix = b"Cunt aou \xC3\xA4\0";
        let add = |start: StringID, lang: u32, seed: u32| {
            let mut text = prefix.to_vec();
            let string = StringID::from_base(start.base() + lang);
            for _ in 0..2 {
                append_string(&mut text, string, [Integer(u64::from(seed))]).unwrap();
            }
            text.strip_prefix(prefix.as_slice()).unwrap().to_vec()
        };
        for (lang, seed, name) in [
            (0, 0, "Invenville"),
            (0, u32::MAX, "Fort Wenfingburg Springs"),
            (20, 0, "Barcelona"),
            (20, u32::MAX, "Vilafranca del Pened\u{e8}s"),
            (8, 3_797_316_664, "Hein\u{e4}l\u{e4}"),
        ] {
            let town = add(SPECSTR_TOWNNAME_START, lang, seed);
            assert_eq!(town, name.repeat(2).into_bytes());
            let company = add(SPECSTR_COMPANY_NAME_START, lang, seed);
            assert_eq!(company, format!("{name} Transport").repeat(2).into_bytes());
        }
    }

    /// Nothing catches `fmt`'s error for a negative width, which a game script can pass.
    #[test]
    fn a_negative_width_ends_the_program() {
        const WHAT: &str = "width/precision is out of range";
        crate::services_assert::isolate_test!(isolate_test_terminates, WHAT);
        install_strings(&[(STR_JUST_NOTHING, code(SCC_ZEROFILL_NUM))]);
        get_string(
            STR_JUST_NOTHING,
            [Integer(5), Integer((-1_i64).cast_unsigned())],
        );
    }

    /// A missing parameter is caught by the string around it, and by nothing for a generated name
    /// that is itself the outermost string.
    #[test]
    fn a_name_without_its_number_ends_the_program() {
        const WHAT: &str = "Trying to read invalid string parameter";
        crate::services_assert::isolate_test!(isolate_test_terminates, WHAT);
        install_strings(&[(STR_JUST_NOTHING, code(SCC_COMMA))]);
        assert_eq!(get_string(STR_JUST_NOTHING, []), b"(invalid parameter)");
        get_string(SPECSTR_TOWNNAME_START, []);
    }
}
