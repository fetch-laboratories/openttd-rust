/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `table/control_codes.h`: the string control codes used for string formatting, displaying,
//! and by strgen to generate the language files.

/// Native `StringControlCode`, retaining every underlying `uint16_t` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StringControlCode(u16);
crate::impl_underlying!(StringControlCode, u16; from_underlying);

impl StringControlCode {
    /// The code in the original's `char32_t` codepoint domain.
    #[must_use]
    pub const fn codepoint(self) -> u32 {
        self.0 as u32
    }
}

/// Defines each enumerator as a [`StringControlCode`] and, under the same name, as the
/// `char32_t` codepoint the original converts it to in text.
macro_rules! control_codes {
    ($($(#[$meta:meta])* $name:ident = $value:literal,)+) => {
        impl StringControlCode {
            $(
                #[doc = concat!("`", stringify!($name), "` of `table/control_codes.h`.")]
                ///
                $(#[$meta])*
                pub const $name: Self = Self($value);
            )+
        }
        $(
            #[doc = concat!("`", stringify!($name), "` as a codepoint.")]
            pub const $name: u32 = StringControlCode::$name.codepoint();
        )+
    };
}

control_codes! {
    SCC_RECORD_SEPARATOR = 0x1e,

    SCC_CONTROL_START = 0xe000,
    SCC_CONTROL_END = 0xe1ff,

    SCC_SPRITE_START = 0xe200,
    SCC_SPRITE_END = 0xe2ff,

    /* All SCC_ENCODED* control codes must have stable ids as they are stored in strings that are saved in savegames. */
    /// Encoded string marker and sub-string parameter.
    SCC_ENCODED = 0xe000,
    /// Encoded text from `OpenTTD`.
    SCC_ENCODED_INTERNAL = 0xe001,
    /// Encoded numeric parameter.
    SCC_ENCODED_NUMERIC = 0xe002,
    /// Encoded string parameter.
    SCC_ENCODED_STRING = 0xe003,

    /* Font selection codes, must be in same order as FontSize enum */
    SCC_FIRST_FONT = 0xe004,
    /// Switch to normal size font.
    SCC_NORMALFONT = 0xe004,
    /// Switch to small font.
    SCC_TINYFONT = 0xe005,
    /// Switch to large font.
    SCC_BIGFONT = 0xe006,
    /// Switch to monospaced font.
    SCC_MONOFONT = 0xe007,
    SCC_LAST_FONT = 0xe007,

    /* Formatting control codes */
    SCC_REVISION = 0xe008,
    SCC_COMPANY_NUM = 0xe009,
    SCC_STATION_FEATURES = 0xe00a,
    SCC_INDUSTRY_NAME = 0xe00b,
    SCC_WAYPOINT_NAME = 0xe00c,
    SCC_STATION_NAME = 0xe00d,
    SCC_DEPOT_NAME = 0xe00e,
    SCC_TOWN_NAME = 0xe00f,
    SCC_GROUP_NAME = 0xe010,
    SCC_VEHICLE_NAME = 0xe011,
    SCC_SIGN_NAME = 0xe012,
    SCC_COMPANY_NAME = 0xe013,
    SCC_PRESIDENT_NAME = 0xe014,
    SCC_ENGINE_NAME = 0xe015,

    SCC_CURRENCY_SHORT = 0xe016,
    SCC_CURRENCY_LONG = 0xe017,

    SCC_CARGO_LONG = 0xe018,
    SCC_CARGO_SHORT = 0xe019,
    SCC_CARGO_TINY = 0xe01a,
    SCC_CARGO_LIST = 0xe01b,
    SCC_POWER = 0xe01c,
    SCC_POWER_TO_WEIGHT = 0xe01d,
    SCC_VOLUME_LONG = 0xe01e,
    SCC_VOLUME_SHORT = 0xe01f,
    SCC_WEIGHT_LONG = 0xe020,
    SCC_WEIGHT_SHORT = 0xe021,
    SCC_FORCE = 0xe022,
    SCC_VELOCITY = 0xe023,
    SCC_HEIGHT = 0xe024,

    SCC_UNITS_DAYS_OR_SECONDS = 0xe025,
    SCC_UNITS_MONTHS_OR_MINUTES = 0xe026,
    SCC_UNITS_YEARS_OR_PERIODS = 0xe027,
    SCC_UNITS_YEARS_OR_MINUTES = 0xe028,

    SCC_DATE_TINY = 0xe029,
    SCC_DATE_SHORT = 0xe02a,
    SCC_DATE_LONG = 0xe02b,
    SCC_DATE_ISO = 0xe02c,

    /* Must be consecutive */
    SCC_STRING1 = 0xe02d,
    SCC_STRING2 = 0xe02e,
    SCC_STRING3 = 0xe02f,
    SCC_STRING4 = 0xe030,
    SCC_STRING5 = 0xe031,
    SCC_STRING6 = 0xe032,
    SCC_STRING7 = 0xe033,

    SCC_STRING = 0xe034,
    SCC_COMMA = 0xe035,
    SCC_DECIMAL = 0xe036,
    SCC_NUM = 0xe037,
    SCC_ZEROFILL_NUM = 0xe038,
    SCC_HEX = 0xe039,
    SCC_BYTES = 0xe03a,

    SCC_RAW_STRING_POINTER = 0xe03b,
    SCC_PLURAL_LIST = 0xe03c,
    SCC_GENDER_LIST = 0xe03d,
    SCC_GENDER_INDEX = 0xe03e,
    SCC_ARG_INDEX = 0xe03f,
    SCC_SET_CASE = 0xe040,
    SCC_SWITCH_CASE = 0xe041,

    /* Colour codes */
    SCC_BLUE = 0xe042,
    SCC_SILVER = 0xe043,
    SCC_GOLD = 0xe044,
    SCC_RED = 0xe045,
    SCC_PURPLE = 0xe046,
    SCC_LTBROWN = 0xe047,
    SCC_ORANGE = 0xe048,
    SCC_GREEN = 0xe049,
    SCC_YELLOW = 0xe04a,
    SCC_DKGREEN = 0xe04b,
    SCC_CREAM = 0xe04c,
    SCC_BROWN = 0xe04d,
    SCC_WHITE = 0xe04e,
    SCC_LTBLUE = 0xe04f,
    SCC_GRAY = 0xe050,
    SCC_DKBLUE = 0xe051,
    SCC_BLACK = 0xe052,
    SCC_COLOUR = 0xe053,
    SCC_PUSH_COLOUR = 0xe054,
    SCC_POP_COLOUR = 0xe055,

    /* The next variables are part of a NewGRF subsystem for creating text strings.
     * It uses a "stack" of bytes and reads from there. */
    SCC_NEWGRF_FIRST = 0xe056,
    /// 7B: Read 4 bytes from the stack.
    SCC_NEWGRF_PRINT_DWORD_SIGNED = 0xe056,
    /// 7C: Read 2 bytes from the stack as signed value.
    SCC_NEWGRF_PRINT_WORD_SIGNED = 0xe057,
    /// 7D: Read 1 byte from the stack as signed value.
    SCC_NEWGRF_PRINT_BYTE_SIGNED = 0xe058,
    /// 7E: Read 2 bytes from the stack as unsigned value.
    SCC_NEWGRF_PRINT_WORD_UNSIGNED = 0xe059,
    /// 8F: Read 4 bytes from the stack as currency.
    SCC_NEWGRF_PRINT_DWORD_CURRENCY = 0xe05a,
    /// 81: Read 2 bytes from the stack as String ID.
    SCC_NEWGRF_PRINT_WORD_STRING_ID = 0xe05b,
    /// 82: Read 2 bytes from the stack as base 1920 date.
    SCC_NEWGRF_PRINT_WORD_DATE_LONG = 0xe05c,
    /// 83: Read 2 bytes from the stack as base 1920 date.
    SCC_NEWGRF_PRINT_WORD_DATE_SHORT = 0xe05d,
    /// 84: Read 2 bytes from the stack as signed speed.
    SCC_NEWGRF_PRINT_WORD_SPEED = 0xe05e,
    /// 87: Read 2 bytes from the stack as long signed volume.
    SCC_NEWGRF_PRINT_WORD_VOLUME_LONG = 0xe05f,
    /// 9A 0D: Read 2 bytes from the stack as long unsigned weight.
    SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG = 0xe060,
    /// 9A 0C: Read 2 bytes from the stack as station name.
    SCC_NEWGRF_PRINT_WORD_STATION_NAME = 0xe061,
    /// 9A 01: Read 8 bytes from the stack as currency.
    SCC_NEWGRF_PRINT_QWORD_CURRENCY = 0xe062,
    /// 9A 06: Read 1 byte from the stack and print it as hex.
    SCC_NEWGRF_PRINT_BYTE_HEX = 0xe063,
    /// 9A 07: Read 2 bytes from the stack and print it as hex.
    SCC_NEWGRF_PRINT_WORD_HEX = 0xe064,
    /// 9A 08: Read 4 bytes from the stack and print it as hex.
    SCC_NEWGRF_PRINT_DWORD_HEX = 0xe065,
    /// 9A 0B: Read 8 bytes from the stack and print it as hex.
    SCC_NEWGRF_PRINT_QWORD_HEX = 0xe066,
    /// 9A 16: Read 4 bytes from the stack as base 0 date.
    SCC_NEWGRF_PRINT_DWORD_DATE_LONG = 0xe067,
    /// 9A 17: Read 4 bytes from the stack as base 0 date.
    SCC_NEWGRF_PRINT_DWORD_DATE_SHORT = 0xe068,
    /// 9A 18: Read 2 bytes from the stack as unsigned power.
    SCC_NEWGRF_PRINT_WORD_POWER = 0xe069,
    /// 9A 19: Read 2 bytes from the stack as short signed volume.
    SCC_NEWGRF_PRINT_WORD_VOLUME_SHORT = 0xe06a,
    /// 9A 1A: Read 2 bytes from the stack as short unsigned weight.
    SCC_NEWGRF_PRINT_WORD_WEIGHT_SHORT = 0xe06b,
    /// 9A 1B: Read 2 + 2 bytes from the stack as cargo type (translated) and unsigned cargo amount.
    SCC_NEWGRF_PRINT_WORD_CARGO_LONG = 0xe06c,
    /// 9A 1C: Read 2 + 2 bytes from the stack as cargo type (translated) and unsigned cargo amount.
    SCC_NEWGRF_PRINT_WORD_CARGO_SHORT = 0xe06d,
    /// 9A 1D: Read 2 + 2 bytes from the stack as cargo type (translated) and unsigned cargo amount.
    SCC_NEWGRF_PRINT_WORD_CARGO_TINY = 0xe06e,
    /// 9A 1E: Read 2 bytes from the stack as cargo name.
    SCC_NEWGRF_PRINT_WORD_CARGO_NAME = 0xe06f,
    /// 9A 21: Read 4 bytes from the stack as unsigned force.
    SCC_NEWGRF_PRINT_DWORD_FORCE = 0xe070,
    /// 9A 03: Pushes 2 bytes onto the stack.
    SCC_NEWGRF_PUSH_WORD = 0xe071,
    /// 85: Discard the next two bytes.
    SCC_NEWGRF_DISCARD_WORD = 0xe072,
    /// 86: Rotate the top 4 words of the stack (W4 W1 W2 W3).
    SCC_NEWGRF_ROTATE_TOP_4_WORDS = 0xe073,
    SCC_NEWGRF_LAST = 0xe073,

    /// Inline another string at the current position, `StringID` is encoded in the string.
    SCC_NEWGRF_STRINL = 0xe074,

    /* Special printable symbols.
     * These are mapped to the original glyphs */
    SCC_LESS_THAN = 0xe23c,
    SCC_GREATER_THAN = 0xe23e,
    SCC_TOWN = 0xe29b,
    SCC_CITY = 0xe29c,
    SCC_LEFT_ARROW = 0xe29d,
    SCC_UP_ARROW = 0xe2a0,
    SCC_DOWN_ARROW = 0xe2aa,
    SCC_CHECKMARK = 0xe2ac,
    SCC_CROSS = 0xe2ad,
    SCC_RIGHT_ARROW = 0xe2af,
    SCC_TRAIN = 0xe2b4,
    SCC_LORRY = 0xe2b5,
    SCC_BUS = 0xe2b6,
    SCC_PLANE = 0xe2b7,
    SCC_SHIP = 0xe2b8,
    SCC_SUPERSCRIPT_M1 = 0xe2b9,
    SCC_SMALL_UP_ARROW = 0xe2bc,
    SCC_SMALL_DOWN_ARROW = 0xe2bd,
}
