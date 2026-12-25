/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Tables of commands for strgen (`table/strgen_tables.h`).

use openttd_core::control_codes::{
    SCC_BIGFONT, SCC_BLACK, SCC_BLUE, SCC_BROWN, SCC_BUS, SCC_BYTES, SCC_CARGO_LIST,
    SCC_CARGO_LONG, SCC_CARGO_SHORT, SCC_CARGO_TINY, SCC_CHECKMARK, SCC_CITY, SCC_COLOUR,
    SCC_COMMA, SCC_COMPANY_NAME, SCC_COMPANY_NUM, SCC_CONTROL_START, SCC_CREAM, SCC_CROSS,
    SCC_CURRENCY_LONG, SCC_CURRENCY_SHORT, SCC_DATE_ISO, SCC_DATE_LONG, SCC_DATE_SHORT,
    SCC_DATE_TINY, SCC_DECIMAL, SCC_DEPOT_NAME, SCC_DKBLUE, SCC_DKGREEN, SCC_DOWN_ARROW,
    SCC_ENGINE_NAME, SCC_FORCE, SCC_GOLD, SCC_GRAY, SCC_GREATER_THAN, SCC_GREEN, SCC_GROUP_NAME,
    SCC_HEIGHT, SCC_HEX, SCC_INDUSTRY_NAME, SCC_LEFT_ARROW, SCC_LESS_THAN, SCC_LORRY, SCC_LTBLUE,
    SCC_LTBROWN, SCC_MONOFONT, SCC_NORMALFONT, SCC_NUM, SCC_ORANGE, SCC_PLANE, SCC_POP_COLOUR,
    SCC_POWER, SCC_POWER_TO_WEIGHT, SCC_PRESIDENT_NAME, SCC_PURPLE, SCC_PUSH_COLOUR,
    SCC_RAW_STRING_POINTER, SCC_RED, SCC_REVISION, SCC_RIGHT_ARROW, SCC_SHIP, SCC_SIGN_NAME,
    SCC_SILVER, SCC_SMALL_DOWN_ARROW, SCC_SMALL_UP_ARROW, SCC_STATION_FEATURES, SCC_STATION_NAME,
    SCC_STRING, SCC_STRING1, SCC_STRING2, SCC_STRING3, SCC_STRING4, SCC_STRING5, SCC_STRING6,
    SCC_STRING7, SCC_TINYFONT, SCC_TOWN, SCC_TOWN_NAME, SCC_TRAIN, SCC_UNITS_DAYS_OR_SECONDS,
    SCC_UNITS_MONTHS_OR_MINUTES, SCC_UNITS_YEARS_OR_MINUTES, SCC_UNITS_YEARS_OR_PERIODS,
    SCC_UP_ARROW, SCC_VEHICLE_NAME, SCC_VELOCITY, SCC_VOLUME_LONG, SCC_VOLUME_SHORT,
    SCC_WAYPOINT_NAME, SCC_WEIGHT_LONG, SCC_WEIGHT_SHORT, SCC_WHITE, SCC_YELLOW, SCC_ZEROFILL_NUM,
};
use openttd_core::string_type::{
    CHAR_TD_LRE, CHAR_TD_LRM, CHAR_TD_LRO, CHAR_TD_PDF, CHAR_TD_RLE, CHAR_TD_RLM, CHAR_TD_RLO,
};
use std::ops::Deref;

/// `CmdFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CmdFlag(u8);

impl CmdFlag {
    /// These commands aren't counted for comparison
    pub const DontCount: Self = Self(0);
    /// These commands support cases
    pub const Case: Self = Self(1);
    /// These commands support genders
    pub const Gender: Self = Self(2);
}

/// `CmdFlags`: `EnumBitSet<CmdFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CmdFlags(u8);
openttd_core::impl_enum_bitset!(CmdFlags, CmdFlag, u8; EMPTY, from_element, set, test);

/// The `ParseCmdProc` of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseCmdProc {
    /// `EmitSingleChar`.
    EmitSingleChar,
    /// `EmitPlural`.
    EmitPlural,
    /// `EmitGender`.
    EmitGender,
}
use ParseCmdProc::{EmitGender, EmitPlural, EmitSingleChar};

/// `CmdStruct`: a command of the language files.
#[derive(Debug)]
pub struct CmdStruct {
    /// The name between the braces.
    pub cmd: &'static str,
    /// What writes the command.
    pub proc: ParseCmdProc,
    /// The character `EmitSingleChar` writes.
    pub value: u32,
    /// The number of parameters the command consumes.
    pub consumes: u8,
    /// The parameter a plural without an offset refers to, relative to the command's first.
    pub default_plural_offset: Option<usize>,
    /// The command's flags.
    pub flags: CmdFlags,
}

/// An entry of [`CMD_STRUCTS`], for the original's `const CmdStruct *`: two are equal if they are
/// the same entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cmd(usize);

impl Cmd {
    /// `FindCmd`: the command named `s`.
    #[must_use]
    pub fn find(s: &[u8]) -> Option<Self> {
        CMD_STRUCTS
            .iter()
            .position(|entry| entry.cmd.as_bytes() == s)
            .map(Self)
    }

    /// `cmd - _cmd_structs`: the index of the entry.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }
}

impl Deref for Cmd {
    type Target = CmdStruct;
    fn deref(&self) -> &CmdStruct {
        &CMD_STRUCTS[self.0]
    }
}

const fn entry(
    cmd: &'static str,
    proc: ParseCmdProc,
    value: u32,
    consumes: u8,
    default_plural_offset: Option<usize>,
    flags: CmdFlags,
) -> CmdStruct {
    CmdStruct {
        cmd,
        proc,
        value,
        consumes,
        default_plural_offset,
        flags,
    }
}

const NONE: CmdFlags = CmdFlags::EMPTY;
const DONT_COUNT: CmdFlags = CmdFlags::from_element(CmdFlag::DontCount);
const CASE: CmdFlags = CmdFlags::from_element(CmdFlag::Case);
const GENDER: CmdFlags = CmdFlags::from_element(CmdFlag::Gender);
const CASE_GENDER: CmdFlags = CASE.set(CmdFlag::Gender);

/// `_cmd_structs`.
#[rustfmt::skip]
pub static CMD_STRUCTS: [CmdStruct; 107] = [
    /* Font size */
    entry("NORMAL_FONT", EmitSingleChar, SCC_NORMALFONT, 0, None, NONE),
    entry("TINY_FONT", EmitSingleChar, SCC_TINYFONT, 0, None, NONE),
    entry("BIG_FONT", EmitSingleChar, SCC_BIGFONT, 0, None, NONE),
    entry("MONO_FONT", EmitSingleChar, SCC_MONOFONT, 0, None, NONE),

    /* Colours */
    entry("BLUE", EmitSingleChar, SCC_BLUE, 0, None, DONT_COUNT),
    entry("SILVER", EmitSingleChar, SCC_SILVER, 0, None, DONT_COUNT),
    entry("GOLD", EmitSingleChar, SCC_GOLD, 0, None, DONT_COUNT),
    entry("RED", EmitSingleChar, SCC_RED, 0, None, DONT_COUNT),
    entry("PURPLE", EmitSingleChar, SCC_PURPLE, 0, None, DONT_COUNT),
    entry("LTBROWN", EmitSingleChar, SCC_LTBROWN, 0, None, DONT_COUNT),
    entry("ORANGE", EmitSingleChar, SCC_ORANGE, 0, None, DONT_COUNT),
    entry("GREEN", EmitSingleChar, SCC_GREEN, 0, None, DONT_COUNT),
    entry("YELLOW", EmitSingleChar, SCC_YELLOW, 0, None, DONT_COUNT),
    entry("DKGREEN", EmitSingleChar, SCC_DKGREEN, 0, None, DONT_COUNT),
    entry("CREAM", EmitSingleChar, SCC_CREAM, 0, None, DONT_COUNT),
    entry("BROWN", EmitSingleChar, SCC_BROWN, 0, None, DONT_COUNT),
    entry("WHITE", EmitSingleChar, SCC_WHITE, 0, None, DONT_COUNT),
    entry("LTBLUE", EmitSingleChar, SCC_LTBLUE, 0, None, DONT_COUNT),
    entry("GRAY", EmitSingleChar, SCC_GRAY, 0, None, DONT_COUNT),
    entry("DKBLUE", EmitSingleChar, SCC_DKBLUE, 0, None, DONT_COUNT),
    entry("BLACK", EmitSingleChar, SCC_BLACK, 0, None, DONT_COUNT),
    entry("COLOUR", EmitSingleChar, SCC_COLOUR, 1, None, NONE),
    entry("PUSH_COLOUR", EmitSingleChar, SCC_PUSH_COLOUR, 0, None, DONT_COUNT),
    entry("POP_COLOUR", EmitSingleChar, SCC_POP_COLOUR, 0, None, DONT_COUNT),

    entry("REV", EmitSingleChar, SCC_REVISION, 0, None, NONE), // openttd revision string

    entry("STRING1", EmitSingleChar, SCC_STRING1, 2, None, CASE_GENDER), // included string that consumes the string id and ONE argument
    entry("STRING2", EmitSingleChar, SCC_STRING2, 3, None, CASE_GENDER), // included string that consumes the string id and TWO arguments
    entry("STRING3", EmitSingleChar, SCC_STRING3, 4, None, CASE_GENDER), // included string that consumes the string id and THREE arguments
    entry("STRING4", EmitSingleChar, SCC_STRING4, 5, None, CASE_GENDER), // included string that consumes the string id and FOUR arguments
    entry("STRING5", EmitSingleChar, SCC_STRING5, 6, None, CASE_GENDER), // included string that consumes the string id and FIVE arguments
    entry("STRING6", EmitSingleChar, SCC_STRING6, 7, None, CASE_GENDER), // included string that consumes the string id and SIX arguments
    entry("STRING7", EmitSingleChar, SCC_STRING7, 8, None, CASE_GENDER), // included string that consumes the string id and SEVEN arguments

    entry("STATION_FEATURES", EmitSingleChar, SCC_STATION_FEATURES, 1, None, NONE), // station features string, icons of the features
    entry("INDUSTRY", EmitSingleChar, SCC_INDUSTRY_NAME, 1, None, CASE_GENDER), // industry, takes an industry #, can have cases
    entry("CARGO_LONG", EmitSingleChar, SCC_CARGO_LONG, 2, Some(1), GENDER),
    entry("CARGO_SHORT", EmitSingleChar, SCC_CARGO_SHORT, 2, Some(1), GENDER), // short cargo description, only ### tons, or ### litres
    entry("CARGO_TINY", EmitSingleChar, SCC_CARGO_TINY, 2, Some(1), NONE), // tiny cargo description with only the amount, not a specifier for the amount or the actual cargo name
    entry("CARGO_LIST", EmitSingleChar, SCC_CARGO_LIST, 1, None, CASE),
    entry("POWER", EmitSingleChar, SCC_POWER, 1, Some(0), NONE),
    entry("POWER_TO_WEIGHT", EmitSingleChar, SCC_POWER_TO_WEIGHT, 1, Some(0), NONE),
    entry("VOLUME_LONG", EmitSingleChar, SCC_VOLUME_LONG, 1, Some(0), NONE),
    entry("VOLUME_SHORT", EmitSingleChar, SCC_VOLUME_SHORT, 1, Some(0), NONE),
    entry("WEIGHT_LONG", EmitSingleChar, SCC_WEIGHT_LONG, 1, Some(0), NONE),
    entry("WEIGHT_SHORT", EmitSingleChar, SCC_WEIGHT_SHORT, 1, Some(0), NONE),
    entry("FORCE", EmitSingleChar, SCC_FORCE, 1, Some(0), NONE),
    entry("VELOCITY", EmitSingleChar, SCC_VELOCITY, 1, Some(0), NONE),
    entry("HEIGHT", EmitSingleChar, SCC_HEIGHT, 1, Some(0), NONE),

    entry("UNITS_DAYS_OR_SECONDS", EmitSingleChar, SCC_UNITS_DAYS_OR_SECONDS, 1, Some(0), GENDER),
    entry("UNITS_MONTHS_OR_MINUTES", EmitSingleChar, SCC_UNITS_MONTHS_OR_MINUTES, 1, Some(0), GENDER),
    entry("UNITS_YEARS_OR_PERIODS", EmitSingleChar, SCC_UNITS_YEARS_OR_PERIODS, 1, Some(0), GENDER),
    entry("UNITS_YEARS_OR_MINUTES", EmitSingleChar, SCC_UNITS_YEARS_OR_MINUTES, 1, Some(0), GENDER),

    entry("P", EmitPlural, 0, 0, None, DONT_COUNT), // plural specifier
    entry("G", EmitGender, 0, 0, None, DONT_COUNT), // gender specifier

    entry("DATE_TINY", EmitSingleChar, SCC_DATE_TINY, 1, None, NONE),
    entry("DATE_SHORT", EmitSingleChar, SCC_DATE_SHORT, 1, None, CASE),
    entry("DATE_LONG", EmitSingleChar, SCC_DATE_LONG, 1, None, CASE),
    entry("DATE_ISO", EmitSingleChar, SCC_DATE_ISO, 1, None, NONE),

    entry("STRING", EmitSingleChar, SCC_STRING, 1, None, CASE_GENDER),
    entry("RAW_STRING", EmitSingleChar, SCC_RAW_STRING_POINTER, 1, None, GENDER),

    /* Numbers */
    entry("COMMA", EmitSingleChar, SCC_COMMA, 1, Some(0), NONE), // Number with comma
    entry("DECIMAL", EmitSingleChar, SCC_DECIMAL, 2, Some(0), NONE), // Number with comma and fractional part. Second parameter is number of fractional digits, first parameter is number times 10**(second parameter).
    entry("NUM", EmitSingleChar, SCC_NUM, 1, Some(0), NONE), // Signed number
    entry("ZEROFILL_NUM", EmitSingleChar, SCC_ZEROFILL_NUM, 2, Some(0), NONE), // Unsigned number with zero fill, e.g. "02". First parameter is number, second minimum length
    entry("BYTES", EmitSingleChar, SCC_BYTES, 1, Some(0), NONE), // Unsigned number with "bytes", i.e. "1.02 MiB or 123 KiB"
    entry("HEX", EmitSingleChar, SCC_HEX, 1, Some(0), NONE), // Hexadecimally printed number

    entry("CURRENCY_LONG", EmitSingleChar, SCC_CURRENCY_LONG, 1, Some(0), NONE),
    entry("CURRENCY_SHORT", EmitSingleChar, SCC_CURRENCY_SHORT, 1, Some(0), NONE), // compact currency

    entry("WAYPOINT", EmitSingleChar, SCC_WAYPOINT_NAME, 1, None, GENDER), // waypoint name
    entry("STATION", EmitSingleChar, SCC_STATION_NAME, 1, None, GENDER),
    entry("DEPOT", EmitSingleChar, SCC_DEPOT_NAME, 2, None, GENDER),
    entry("TOWN", EmitSingleChar, SCC_TOWN_NAME, 1, None, GENDER),
    entry("GROUP", EmitSingleChar, SCC_GROUP_NAME, 1, None, GENDER),
    entry("SIGN", EmitSingleChar, SCC_SIGN_NAME, 1, None, GENDER),
    entry("ENGINE", EmitSingleChar, SCC_ENGINE_NAME, 1, None, GENDER),
    entry("VEHICLE", EmitSingleChar, SCC_VEHICLE_NAME, 1, None, GENDER),
    entry("COMPANY", EmitSingleChar, SCC_COMPANY_NAME, 1, None, GENDER),
    entry("COMPANY_NUM", EmitSingleChar, SCC_COMPANY_NUM, 1, None, NONE),
    entry("PRESIDENT_NAME", EmitSingleChar, SCC_PRESIDENT_NAME, 1, None, GENDER),

    entry("SPACE", EmitSingleChar, b' ' as u32, 0, None, DONT_COUNT),
    entry("", EmitSingleChar, b'\n' as u32, 0, None, DONT_COUNT),
    entry("{", EmitSingleChar, b'{' as u32, 0, None, DONT_COUNT),
    entry("UP_ARROW", EmitSingleChar, SCC_UP_ARROW, 0, None, DONT_COUNT),
    entry("SMALL_UP_ARROW", EmitSingleChar, SCC_SMALL_UP_ARROW, 0, None, DONT_COUNT),
    entry("SMALL_DOWN_ARROW", EmitSingleChar, SCC_SMALL_DOWN_ARROW, 0, None, DONT_COUNT),
    entry("TRAIN", EmitSingleChar, SCC_TRAIN, 0, None, DONT_COUNT),
    entry("LORRY", EmitSingleChar, SCC_LORRY, 0, None, DONT_COUNT),
    entry("BUS", EmitSingleChar, SCC_BUS, 0, None, DONT_COUNT),
    entry("PLANE", EmitSingleChar, SCC_PLANE, 0, None, DONT_COUNT),
    entry("SHIP", EmitSingleChar, SCC_SHIP, 0, None, DONT_COUNT),
    entry("NBSP", EmitSingleChar, 0xA0, 0, None, DONT_COUNT),
    entry("COPYRIGHT", EmitSingleChar, 0xA9, 0, None, DONT_COUNT),
    entry("DOWN_ARROW", EmitSingleChar, SCC_DOWN_ARROW, 0, None, DONT_COUNT),
    entry("CHECKMARK", EmitSingleChar, SCC_CHECKMARK, 0, None, DONT_COUNT),
    entry("CROSS", EmitSingleChar, SCC_CROSS, 0, None, DONT_COUNT),
    entry("LEFT_ARROW", EmitSingleChar, SCC_LEFT_ARROW, 0, None, DONT_COUNT),
    entry("RIGHT_ARROW", EmitSingleChar, SCC_RIGHT_ARROW, 0, None, DONT_COUNT),
    entry("SMALL_LEFT_ARROW", EmitSingleChar, SCC_LESS_THAN, 0, None, DONT_COUNT),
    entry("SMALL_RIGHT_ARROW", EmitSingleChar, SCC_GREATER_THAN, 0, None, DONT_COUNT),
    entry("TOWN_ICON", EmitSingleChar, SCC_TOWN, 0, None, DONT_COUNT),
    entry("CITY_ICON", EmitSingleChar, SCC_CITY, 0, None, DONT_COUNT),

    /* The following are directional formatting codes used to get the RTL strings right:
     * http://www.unicode.org/unicode/reports/tr9/#Directional_Formatting_Codes */
    entry("LRM", EmitSingleChar, CHAR_TD_LRM, 0, None, DONT_COUNT),
    entry("RLM", EmitSingleChar, CHAR_TD_RLM, 0, None, DONT_COUNT),
    entry("LRE", EmitSingleChar, CHAR_TD_LRE, 0, None, DONT_COUNT),
    entry("RLE", EmitSingleChar, CHAR_TD_RLE, 0, None, DONT_COUNT),
    entry("LRO", EmitSingleChar, CHAR_TD_LRO, 0, None, DONT_COUNT),
    entry("RLO", EmitSingleChar, CHAR_TD_RLO, 0, None, DONT_COUNT),
    entry("PDF", EmitSingleChar, CHAR_TD_PDF, 0, None, DONT_COUNT),
];

/// `EmitGender`'s assertion `IsInsideBS(cmd->value, SCC_CONTROL_START, UINT8_MAX)`, for every
/// command that can have a gender: the number of commands that would fail it.
const fn gender_values_outside_control_codes() -> usize {
    let mut outside = 0;
    let mut i = 0;
    while i < CMD_STRUCTS.len() {
        let cmd = &CMD_STRUCTS[i];
        if cmd.flags.test(CmdFlag::Gender)
            && !(cmd.value >= SCC_CONTROL_START && cmd.value - SCC_CONTROL_START < u8::MAX as u32)
        {
            outside += 1;
        }
        i += 1;
    }
    outside
}
const _: [(); 0] = [(); gender_values_outside_control_codes()];

/// Description of a plural form
#[derive(Debug)]
pub struct PluralForm {
    /// The number of plural forms
    pub plural_count: usize,
    /// Human readable description of the form
    pub description: &'static str,
    /// Plural names
    pub names: &'static str,
}

/// All plural forms used
#[rustfmt::skip]
pub static PLURAL_FORMS: [PluralForm; 15] = [
    PluralForm { plural_count: 2, description: "Two forms: special case for 1.", names: "\"1\" \"other\"" },
    PluralForm { plural_count: 1, description: "Only one form.", names: "\"other\"" },
    PluralForm { plural_count: 2, description: "Two forms: special case for 0 to 1.", names: "\"0..1\" \"other\"" },
    PluralForm { plural_count: 3, description: "Three forms: special cases for 0, and numbers ending in 1 except when ending in 11.", names: "\"1,21,31,...\" \"other\" \"0\"" },
    PluralForm { plural_count: 5, description: "Five forms: special cases for 1, 2, 3 to 6, and 7 to 10.", names: "\"1\" \"2\" \"3..6\" \"7..10\" \"other\"" },
    PluralForm { plural_count: 3, description: "Three forms: special cases for numbers ending in 1 except when ending in 11, and 2 to 9 except when ending in 12 to 19.", names: "\"1,21,31,...\" \"2..9,22..29,32..39,...\" \"other\"" },
    PluralForm { plural_count: 3, description: "Three forms: special cases for numbers ending in 1 except when ending in 11, and 2 to 4 except when ending in 12 to 14.", names: "\"1,21,31,...\" \"2..4,22..24,32..34,...\" \"other\"" },
    PluralForm { plural_count: 3, description: "Three forms: special cases for 1, and numbers ending in 2 to 4 except when ending in 12 to 14.", names: "\"1\" \"2..4,22..24,32..34,...\" \"other\"" },
    PluralForm { plural_count: 4, description: "Four forms: special cases for numbers ending in 01, 02, and 03 to 04.", names: "\"1,101,201,...\" \"2,102,202,...\" \"3..4,103..104,203..204,...\" \"other\"" },
    PluralForm { plural_count: 2, description: "Two forms: special case for numbers ending in 1 except when ending in 11.", names: "\"1,21,31,...\" \"other\"" },
    PluralForm { plural_count: 3, description: "Three forms: special cases for 1, and 2 to 4.", names: "\"1\" \"2..4\" \"other\"" },
    PluralForm { plural_count: 2, description: "Two forms: cases for numbers ending with a consonant, and with a vowel.", names: "\"yeong,il,sam,yuk,chil,pal\" \"i,sa,o,gu\"" },
    PluralForm { plural_count: 4, description: "Four forms: special cases for 1, 0 and numbers ending in 02 to 10, and numbers ending in 11 to 19.", names: "\"1\" \"0,2..10,102..110,202..210,...\" \"11..19,111..119,211..219,...\" \"other\"" },
    PluralForm { plural_count: 4, description: "Four forms: special cases for 1 and 11, 2 and 12, 3..10 and 13..19.", names: "\"1,11\" \"2,12\" \"3..10,13..19\" \"other\"" },
    PluralForm { plural_count: 3, description: "Three forms: special cases for 1, 0 and numbers ending in 01 to 19.", names: "\"1\" \"0,2..19,101..119,201..219,...\" \"other\"" },
];

/// All pragmas used, each with its name, flags, default and description.
///
/// Flags:
/// - `0` = nothing
/// - `t` = translator editable
/// - `l` = ltr/rtl choice
/// - `p` = plural choice
/// - `d` = separator char (replace spaces with `{NBSP}`)
/// - `x1` = hexadecimal number of 1 byte
/// - `x2` = hexadecimal number of 2 bytes
/// - `g` = gender
/// - `c` = cases
/// - `a` = array, i.e. list of strings
#[rustfmt::skip]
pub static PRAGMAS: [[&str; 4]; 12] = [
    /* name, flags, default, description */
    ["name", "0", "", "English name for the language"],
    ["ownname", "t", "", "Localised name for the language"],
    ["isocode", "0", "", "ISO code for the language"],
    ["plural", "tp", "0", "Plural form to use"],
    ["textdir", "tl", "ltr", "Text direction. Either ltr (left-to-right) or rtl (right-to-left)"],
    ["digitsep", "td", ",", "Digit grouping separator for non-currency numbers"],
    ["digitsepcur", "td", ",", "Digit grouping separator for currency numbers"],
    ["decimalsep", "td", ".", "Decimal separator"],
    ["winlangid", "x2", "0x0000", "Language ID for Windows"],
    ["grflangid", "x1", "0x00", "Language ID for NewGRFs"],
    ["gender", "tag", "", "List of genders"],
    ["case", "tac", "", "List of cases"],
];

/// `LANGUAGE_MAX_PLURAL_FORMS`: the plural form with the most amount of cases.
#[must_use]
pub fn max_plural_forms() -> usize {
    PLURAL_FORMS
        .iter()
        .map(|pf| pf.plural_count)
        .max()
        .unwrap_or(0)
}
