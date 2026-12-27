/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The text stack of `newgrf_text.cpp`: the parameters that a `NewGRF` puts on a stack of bytes for
//! its strings.

use crate::cargo_registry::get_cargo_translation;
use crate::cargo_type::{CargoType, CargoTypes};
use crate::control_codes::{
    SCC_ARG_INDEX, SCC_CARGO_LIST, SCC_CARGO_LONG, SCC_CARGO_SHORT, SCC_CARGO_TINY, SCC_COMMA,
    SCC_CURRENCY_LONG, SCC_DATE_LONG, SCC_DATE_SHORT, SCC_FORCE, SCC_GENDER_INDEX, SCC_GENDER_LIST,
    SCC_HEX, SCC_NEWGRF_DISCARD_WORD, SCC_NEWGRF_PRINT_BYTE_HEX, SCC_NEWGRF_PRINT_BYTE_SIGNED,
    SCC_NEWGRF_PRINT_DWORD_CURRENCY, SCC_NEWGRF_PRINT_DWORD_DATE_LONG,
    SCC_NEWGRF_PRINT_DWORD_DATE_SHORT, SCC_NEWGRF_PRINT_DWORD_FORCE, SCC_NEWGRF_PRINT_DWORD_HEX,
    SCC_NEWGRF_PRINT_DWORD_SIGNED, SCC_NEWGRF_PRINT_QWORD_CURRENCY, SCC_NEWGRF_PRINT_QWORD_HEX,
    SCC_NEWGRF_PRINT_WORD_CARGO_LONG, SCC_NEWGRF_PRINT_WORD_CARGO_NAME,
    SCC_NEWGRF_PRINT_WORD_CARGO_SHORT, SCC_NEWGRF_PRINT_WORD_CARGO_TINY,
    SCC_NEWGRF_PRINT_WORD_DATE_LONG, SCC_NEWGRF_PRINT_WORD_DATE_SHORT, SCC_NEWGRF_PRINT_WORD_HEX,
    SCC_NEWGRF_PRINT_WORD_POWER, SCC_NEWGRF_PRINT_WORD_SIGNED, SCC_NEWGRF_PRINT_WORD_SPEED,
    SCC_NEWGRF_PRINT_WORD_STATION_NAME, SCC_NEWGRF_PRINT_WORD_STRING_ID,
    SCC_NEWGRF_PRINT_WORD_UNSIGNED, SCC_NEWGRF_PRINT_WORD_VOLUME_LONG,
    SCC_NEWGRF_PRINT_WORD_VOLUME_SHORT, SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG,
    SCC_NEWGRF_PRINT_WORD_WEIGHT_SHORT, SCC_NEWGRF_PUSH_WORD, SCC_NEWGRF_ROTATE_TOP_4_WORDS,
    SCC_NEWGRF_STRINL, SCC_PLURAL_LIST, SCC_POWER, SCC_SET_CASE, SCC_STATION_NAME, SCC_SWITCH_CASE,
    SCC_VELOCITY, SCC_VOLUME_LONG, SCC_VOLUME_SHORT, SCC_WEIGHT_LONG, SCC_WEIGHT_SHORT,
};
use crate::newgrf::{GRFFile, GRFFileRef};
use crate::newgrf_stringmapping::map_grf_string_id;
use crate::newgrf_text::get_grf_string_id;
use crate::newgrf_text_type::GRFStringID;
use crate::services_assert::not_reached;
use crate::strings::{get_string_ptr, get_string_with_params, log_error};
use crate::strings_internal::StringParameter;
use crate::strings_type::StringID;
use crate::strings_type::StringParameterData::Integer;
use crate::table::strings::STR_NULL;
use crate::timer_game_calendar::CalendarTime;
use openttd_core::string_consumer::StringConsumer;

/// `TextRefStack`.
struct TextRefStack<'a> {
    stack: Vec<u8>,
    grffile: GRFFileRef<'a>,
}

impl<'a> TextRefStack<'a> {
    fn new(grffile: GRFFileRef<'a>, textstack: &[i32]) -> Self {
        // for translations it is reasonable to push 3 word and rotate them
        let mut stack = Vec::with_capacity(textstack.len() * 4 + 6);
        for value in textstack.iter().rev() {
            // `PushDWord`: the lowest byte ends on top.
            stack.extend_from_slice(&value.to_be_bytes());
        }
        Self { stack, grffile }
    }

    /// The next `N` bytes, the top one first; a byte that is missing is zero.
    fn pop<const N: usize>(&mut self) -> [u8; N] {
        std::array::from_fn(|_| self.stack.pop().unwrap_or(0))
    }

    /// `PopUnsignedWord`.
    fn pop_unsigned_word(&mut self) -> u16 {
        u16::from_le_bytes(self.pop())
    }

    /// `PopUnsignedDWord`.
    fn pop_unsigned_dword(&mut self) -> u32 {
        u32::from_le_bytes(self.pop())
    }

    /// `RotateTop4Words`: rotate the top four words down: W1, W2, W3, W4 -> W4, W1, W2, W3
    fn rotate_top4_words(&mut self) {
        let w1 = self.pop_unsigned_word();
        let w2 = self.pop_unsigned_word();
        let w3 = self.pop_unsigned_word();
        let w4 = self.pop_unsigned_word();
        self.push_word(w3);
        self.push_word(w2);
        self.push_word(w1);
        self.push_word(w4);
    }

    /// `PushWord`.
    fn push_word(&mut self, w: u16) {
        self.stack.extend_from_slice(&w.to_be_bytes());
    }
}

/// `ProcessNewGRFStringControlCode`: process `NewGRF` string control code instructions. `scc` is
/// the string control code that has been read, and `consumer` the string that we are reading from.
#[expect(
    clippy::cast_possible_truncation,
    reason = "PushWord's uint16_t of a character, and GetCargoTranslation's uint8_t of a word"
)]
fn process_newgrf_string_control_code(
    scc: u32,
    consumer: &mut StringConsumer<'_>,
    stack: &mut TextRefStack<'_>,
    params: &mut Vec<StringParameter<'_>>,
) {
    /* There is data on the NewGRF text stack, and we want to move them to OpenTTD's string stack.
     * After this call, a new call is made with `modify_parameters` set to false when the string is finally formatted. */
    let mut push = |value: i64| {
        params.push(Integer(value.cast_unsigned()).into());
    };
    match scc {
        SCC_PLURAL_LIST | SCC_GENDER_LIST => {
            if scc == SCC_PLURAL_LIST {
                consumer.read_uint8(log_error); // plural form
            }
            consumer.read_uint8(log_error); // offset

            /* plural and gender choices cannot contain any string commands, so just skip the whole thing */
            let num = consumer.read_uint8(log_error);
            let mut total_len = 0;
            for _ in 0..num {
                total_len += usize::from(consumer.read_uint8(log_error));
            }
            consumer.read_len(total_len, log_error);
        }

        SCC_SWITCH_CASE => {
            /* skip all cases and continue with default case */
            let num = consumer.read_uint8(log_error);
            for _ in 0..num {
                consumer.read_uint8(log_error);
                let len = consumer.read_uint16_le(log_error);
                consumer.read_len(usize::from(len), log_error);
            }
            consumer.read_uint16_le(log_error); // length of default
        }

        SCC_GENDER_INDEX | SCC_SET_CASE => {
            consumer.read_uint8(log_error);
        }

        SCC_ARG_INDEX => not_reached(),

        SCC_NEWGRF_PRINT_BYTE_SIGNED => push(i8::from_le_bytes(stack.pop()).into()),
        SCC_NEWGRF_PRINT_QWORD_CURRENCY => push(i64::from_le_bytes(stack.pop())),

        SCC_NEWGRF_PRINT_DWORD_CURRENCY | SCC_NEWGRF_PRINT_DWORD_SIGNED => {
            push(i32::from_le_bytes(stack.pop()).into());
        }

        SCC_NEWGRF_PRINT_BYTE_HEX => push(u8::from_le_bytes(stack.pop()).into()),
        SCC_NEWGRF_PRINT_QWORD_HEX => params.push(Integer(u64::from_le_bytes(stack.pop())).into()),

        SCC_NEWGRF_PRINT_WORD_SPEED
        | SCC_NEWGRF_PRINT_WORD_VOLUME_LONG
        | SCC_NEWGRF_PRINT_WORD_VOLUME_SHORT
        | SCC_NEWGRF_PRINT_WORD_SIGNED => push(i16::from_le_bytes(stack.pop()).into()),

        SCC_NEWGRF_PRINT_WORD_HEX
        | SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG
        | SCC_NEWGRF_PRINT_WORD_WEIGHT_SHORT
        | SCC_NEWGRF_PRINT_WORD_POWER
        | SCC_NEWGRF_PRINT_WORD_STATION_NAME
        | SCC_NEWGRF_PRINT_WORD_UNSIGNED => push(stack.pop_unsigned_word().into()),

        SCC_NEWGRF_PRINT_DWORD_FORCE
        | SCC_NEWGRF_PRINT_DWORD_DATE_LONG
        | SCC_NEWGRF_PRINT_DWORD_DATE_SHORT
        | SCC_NEWGRF_PRINT_DWORD_HEX => push(stack.pop_unsigned_dword().into()),

        /* Dates from NewGRFs have 1920-01-01 as their zero point, convert it to OpenTTD's epoch. */
        SCC_NEWGRF_PRINT_WORD_DATE_LONG | SCC_NEWGRF_PRINT_WORD_DATE_SHORT => {
            let date = CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base()
                + i32::from(stack.pop_unsigned_word());
            push(date.into());
        }

        SCC_NEWGRF_DISCARD_WORD => {
            stack.pop_unsigned_word();
        }

        SCC_NEWGRF_ROTATE_TOP_4_WORDS => stack.rotate_top4_words(),
        SCC_NEWGRF_PUSH_WORD => stack.push_word(consumer.read_utf8_or(0, log_error) as u16),

        SCC_NEWGRF_PRINT_WORD_CARGO_LONG
        | SCC_NEWGRF_PRINT_WORD_CARGO_SHORT
        | SCC_NEWGRF_PRINT_WORD_CARGO_TINY => {
            let cargo =
                get_cargo_translation(stack.pop_unsigned_word() as u8, stack.grffile, false);
            push(cargo.base().into());
            push(stack.pop_unsigned_word().into());
        }

        SCC_NEWGRF_STRINL => {
            let stringid = StringID::from_base(consumer.read_utf8_or(STR_NULL.base(), log_error));
            /* We also need to handle the substring's stack usage. */
            handle_newgrf_string_control_codes(stringid, stack, params);
        }

        SCC_NEWGRF_PRINT_WORD_STRING_ID => {
            let str = GRFStringID::from_base(u32::from(stack.pop_unsigned_word()));
            let stringid = map_grf_string_id(stack.grffile.grfid(), str);
            params.push(Integer(u64::from(stringid.base())).into());
            /* We also need to handle the substring's stack usage. */
            handle_newgrf_string_control_codes(stringid, stack, params);
        }

        SCC_NEWGRF_PRINT_WORD_CARGO_NAME => {
            let cargo =
                get_cargo_translation(stack.pop_unsigned_word() as u8, stack.grffile, false);
            let mut cargoes = CargoTypes::from_base(0);
            if cargo < CargoType::NUM_CARGO {
                cargoes.set_bit(cargo);
            }
            params.push(Integer(cargoes.base()).into());
        }

        _ => {}
    }
}

/// `RemapNewGRFStringControlCode`: emit `OpenTTD`'s internal string code for the different `NewGRF`
/// string codes. `consumer` moves forward if `SCC_NEWGRF_PUSH_WORD` is found.
pub(crate) fn remap_newgrf_string_control_code(scc: u32, consumer: &mut StringConsumer<'_>) -> u32 {
    match scc {
        SCC_NEWGRF_PRINT_DWORD_SIGNED
        | SCC_NEWGRF_PRINT_WORD_SIGNED
        | SCC_NEWGRF_PRINT_BYTE_SIGNED
        | SCC_NEWGRF_PRINT_WORD_UNSIGNED => SCC_COMMA,

        SCC_NEWGRF_PRINT_BYTE_HEX
        | SCC_NEWGRF_PRINT_WORD_HEX
        | SCC_NEWGRF_PRINT_DWORD_HEX
        | SCC_NEWGRF_PRINT_QWORD_HEX => SCC_HEX,

        SCC_NEWGRF_PRINT_DWORD_CURRENCY | SCC_NEWGRF_PRINT_QWORD_CURRENCY => SCC_CURRENCY_LONG,

        SCC_NEWGRF_PRINT_WORD_DATE_LONG | SCC_NEWGRF_PRINT_DWORD_DATE_LONG => SCC_DATE_LONG,

        SCC_NEWGRF_PRINT_WORD_DATE_SHORT | SCC_NEWGRF_PRINT_DWORD_DATE_SHORT => SCC_DATE_SHORT,

        SCC_NEWGRF_PRINT_WORD_SPEED => SCC_VELOCITY,

        SCC_NEWGRF_PRINT_WORD_VOLUME_LONG => SCC_VOLUME_LONG,

        SCC_NEWGRF_PRINT_WORD_VOLUME_SHORT => SCC_VOLUME_SHORT,

        SCC_NEWGRF_PRINT_WORD_WEIGHT_LONG => SCC_WEIGHT_LONG,

        SCC_NEWGRF_PRINT_WORD_WEIGHT_SHORT => SCC_WEIGHT_SHORT,

        SCC_NEWGRF_PRINT_WORD_POWER => SCC_POWER,

        SCC_NEWGRF_PRINT_DWORD_FORCE => SCC_FORCE,

        SCC_NEWGRF_PRINT_WORD_CARGO_LONG => SCC_CARGO_LONG,

        SCC_NEWGRF_PRINT_WORD_CARGO_SHORT => SCC_CARGO_SHORT,

        SCC_NEWGRF_PRINT_WORD_CARGO_TINY => SCC_CARGO_TINY,

        SCC_NEWGRF_PRINT_WORD_CARGO_NAME => SCC_CARGO_LIST,

        SCC_NEWGRF_PRINT_WORD_STATION_NAME => SCC_STATION_NAME,

        /* These NewGRF string codes modify the NewGRF stack or otherwise do not map to OpenTTD string codes. */
        SCC_NEWGRF_PUSH_WORD => {
            consumer.read_utf8(log_error);
            0
        }

        SCC_NEWGRF_DISCARD_WORD | SCC_NEWGRF_ROTATE_TOP_4_WORDS => 0,

        _ => scc,
    }
}

/// `HandleNewGRFStringControlCodes`: handle control codes in the `NewGRF` string `stringid`,
/// processing the stack and filling parameters.
#[expect(unsafe_code, reason = "reads a string that stays as it is")]
fn handle_newgrf_string_control_codes(
    stringid: StringID,
    stack: &mut TextRefStack<'_>,
    params: &mut Vec<StringParameter<'_>>,
) {
    // SAFETY: Nothing below loads strings.
    let mut consumer = StringConsumer::new(unsafe { get_string_ptr(stringid) });
    while consumer.any_bytes_left() {
        let scc = consumer.read_utf8(log_error);
        process_newgrf_string_control_code(scc, &mut consumer, stack, params);
    }
}

/// `GetGRFStringTextStackParameters`: process the text ref stack for a GRF String and return its
/// parameters.
pub(crate) fn get_grf_string_text_stack_parameters(
    grffile: GRFFileRef<'_>,
    stringid: StringID,
    textstack: &[i32],
) -> Vec<StringParameter<'static>> {
    if stringid == StringID::INVALID_STRING_ID {
        return Vec::new();
    }

    let mut params = Vec::with_capacity(20);

    let mut stack = TextRefStack::new(grffile, textstack);
    handle_newgrf_string_control_codes(stringid, &mut stack, &mut params);

    params
}

/// `GetGRFStringWithTextStack`: format a GRF string using the text ref stack for parameters.
#[must_use]
pub fn get_grf_string_with_text_stack(
    grffile: GRFFileRef<'_>,
    grfstringid: GRFStringID,
    textstack: &[i32],
) -> Vec<u8> {
    let stringid = get_grf_string_id(grffile.grfid(), grfstringid);
    let mut params = get_grf_string_text_stack_parameters(grffile, stringid, textstack);
    get_string_with_params(stringid, &mut params)
}

/// `GetGRFStringWithTextStack` for C++: append the string to `result`, a `std::string`.
///
/// # Safety
/// `grffile` is a live file, `textstack` addresses `count` readable registers, and `result` is a
/// live `std::string`.
#[expect(
    unsafe_code,
    reason = "an export over the caller's file, registers and result"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_grf_string_with_text_stack(
    grffile: *const GRFFile,
    grfstringid: u32,
    textstack: *const i32,
    count: usize,
    result: *mut std::ffi::c_void,
) {
    // SAFETY: This function's contract.
    unsafe {
        let text = get_grf_string_with_text_stack(
            GRFFileRef::of(crate::services::shared(), grffile),
            GRFStringID::from_base(grfstringid),
            crate::services::ffi_slice(textstack, count),
        );
        crate::string_services::append(result, &text);
    }
}
