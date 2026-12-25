/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `StrMakeValid` and `StrValid` of `string.cpp`.

use crate::control_codes::{
    SCC_ENCODED, SCC_ENCODED_INTERNAL, SCC_ENCODED_NUMERIC, SCC_ENCODED_STRING,
    SCC_RECORD_SEPARATOR, SCC_SPRITE_END, SCC_SPRITE_START,
};
use crate::string_func::is_printable;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::utf8;

/// One scan decision. C++ commits consumption before any output/allocation.
#[derive(Debug)]
#[repr(C)]
pub struct Step {
    /// Input bytes the decision covers.
    pub consumed: usize,
    /// The character to write; empty for none.
    pub output: utf8::Encoded,
    /// Whether the scan ends here.
    pub stopped: u8,
}

fn sprite(codepoint: u32) -> bool {
    (SCC_SPRITE_START..=SCC_SPRITE_END).contains(&codepoint)
}
/// `IsSccEncodedCode`: whether this is an encoded string control code.
fn is_scc_encoded_code(codepoint: u32) -> bool {
    matches!(
        codepoint,
        SCC_RECORD_SEPARATOR
            | SCC_ENCODED
            | SCC_ENCODED_INTERNAL
            | SCC_ENCODED_NUMERIC
            | SCC_ENCODED_STRING
    )
}

/// One `StrMakeValid` decision; the caller commits consumption before output.
#[must_use]
pub fn step(bytes: &[u8], settings: StringValidationSettings) -> Step {
    let decoded = utf8::decode(bytes);
    let mut result = Step {
        consumed: decoded.length,
        output: utf8::encode(0x0011_0000),
        stopped: 0,
    };
    if bytes.is_empty() {
        result.stopped = 1;
    } else if decoded.length == 0 {
        /* Maybe the next byte is still a valid character? */
        // Malformed bytes never emit '?'.
        result.consumed = 1;
    } else if decoded.codepoint == 0 {
        result.stopped = 1;
    } else {
        let codepoint = decoded.codepoint;
        let newline = settings.test(StringValidationSetting::AllowNewline);
        if (is_printable(codepoint) && !sprite(codepoint))
            || (settings.test(StringValidationSetting::AllowControlCode)
                && is_scc_encoded_code(codepoint))
            || (newline && codepoint == 10)
        {
            result.output = utf8::encode(codepoint);
        } else if newline && codepoint == 13 && bytes[decoded.length..].starts_with(b"\n") {
            /* Skip carriage return if followed by newline. */
            // LF is consumed by the next decision.
        } else if settings.test(StringValidationSetting::ReplaceTabCrNlWithSpace)
            && matches!(codepoint, 9 | 10 | 13)
        {
            /* Replace the tab, carriage return or newline with a space. */
            result.output = utf8::encode(u32::from(b' '));
        } else if settings.test(StringValidationSetting::ReplaceWithQuestionMark) {
            /* Replace the undesirable character with a question mark. */
            result.output = utf8::encode(u32::from(b'?'));
        }
    }
    result
}

/// `StrMakeValid`'s default settings.
pub const DEFAULT_SETTINGS: StringValidationSettings =
    StringValidationSettings::from_element(StringValidationSetting::ReplaceWithQuestionMark);

/// `StrMakeValid(str)`, with its default settings.
#[must_use]
pub fn str_make_valid(bytes: &[u8]) -> Vec<u8> {
    make_valid(bytes, DEFAULT_SETTINGS)
}

/// `StrMakeValid(str, settings)`: the scan decisions of `step`, appended to a new string.
#[must_use]
pub fn make_valid(bytes: &[u8], settings: StringValidationSettings) -> Vec<u8> {
    let mut result = Vec::new();
    make_valid_into(bytes, settings, |bytes| result.extend_from_slice(bytes));
    result
}

/// `StrMakeValid`'s shared scan with output appended to the caller's existing string.
/// Empty output decisions do not invoke `append`.
pub fn make_valid_into(
    mut bytes: &[u8],
    settings: StringValidationSettings,
    mut append: impl FnMut(&[u8]),
) {
    /* Assume the ABSOLUTE WORST to be in str as it comes from the outside. */
    while !bytes.is_empty() {
        let step = step(bytes, settings);
        bytes = &bytes[step.consumed..];
        if step.stopped != 0 {
            break;
        }
        if step.output.length != 0 {
            append(&step.output.bytes[..step.output.length]);
        }
    }
    /* String termination, if needed, is left to the caller of this function. */
}

/// `StrValid`: printable characters and NUL termination in a fixed-length buffer.
/// This is a span rather than a C string because termination is being checked.
#[must_use]
pub fn valid(bytes: &[u8]) -> bool {
    /* Assume the ABSOLUTE WORST to be in str as it comes from the outside. */
    let mut position = 0;
    while position < bytes.len() {
        let decoded = utf8::decode(&bytes[position..]);
        if decoded.length == 0 {
            return false; // invalid codepoint
        }
        if decoded.codepoint == 0 {
            return true; // NUL termination
        }
        if !is_printable(decoded.codepoint) || sprite(decoded.codepoint) {
            return false;
        }
        position += decoded.length;
    }
    false // missing NUL termination
}
