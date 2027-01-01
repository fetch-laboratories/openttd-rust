/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to the gfx engine (`gfx.cpp`, `gfx_func.h`): the screen, the cursor, drawing
//! shapes, sprites and text, measuring text, and the width of characters.
//!
//! Contract: everything here runs under the game-state mutex or at startup, on whichever thread
//! holds it. C++ reads and writes the variables of `gfx_func.h` in place under the same mutex. On
//! the main thread, which draws, the video drivers write the size of `_screen`, the keys, the
//! buttons and the mouse's members of `_cursor`; there the windows, viewports and screenshots
//! write `_cur_dpi` and `_cursor`, and a screenshot replaces `_screen` for a while.
//!
//! Four uses are outside the mutex, as in the original. The game thread reads `_game_speed`
//! between two loops via relaxed atomic loads matching the shared atomic stores (Tab changes the
//! speed on the main thread while the game thread reads it). The main thread stores
//! `_screen.dst_ptr` when it locks and unlocks the video buffer, and reads `_screen` while it
//! animates the palette ([`crate::blitter`]) and paints. So what the game thread can reach loads
//! only the size of `_screen`, field by field; only the main thread copies the record or loads its
//! `dst_ptr`. The main thread also points `_cur_dpi` at `_screen` before `OpenGL` draws the
//! cursor. Only what draws uses `_cur_dpi`, and the game thread draws nothing.
//!
//! No reference to a variable lasts over a call that leaves its module: a window may mark blocks,
//! set the cursor or point `_cur_dpi` elsewhere while it paints.
//!
//! The width table is under the contract of the font caches, [`crate::fontcache`].

pub(crate) mod cursor;
pub(crate) mod screen;
pub(crate) mod shapes;
pub(crate) mod sprites;
#[cfg(test)]
pub(crate) mod testing;
pub(crate) mod text;

use crate::fontcache::clear_font_caches;
use crate::fontcache::truetypefontcache::{get_glyph_width, map_char_to_glyph};
use crate::game_state::GameState;
use crate::gfx_type::{FontSize, FontSizes};

/// The first character of the width table.
const FIRST: u32 = 32;
/// The number of characters in the width table.
const COUNT: usize = 224;

/// `_stringwidth_table`: cache containing width of often used characters. See
/// [`get_character_width`].
static STRINGWIDTH_TABLE: GameState<[[u8; COUNT]; FontSize::FS_END.index()]> =
    GameState::new([[0; COUNT]; _]);

/// `GetGlyphWidth(size, key)`: get the width of a glyph, cut to the 8 bits that every caller keeps.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the conversion to the `uint8_t` of the table and of `GetCharacterWidth`"
)]
fn glyph_width(size: FontSize, key: u32) -> u8 {
    get_glyph_width(size, map_char_to_glyph(size, key, true)) as u8
}

/// `LoadStringWidthTable`: initialize [`STRINGWIDTH_TABLE`] for the specified font sizes.
#[expect(unsafe_code, reason = "stores to the module's static")]
pub(crate) fn load_string_width_table(fontsizes: FontSizes) {
    clear_font_caches(fontsizes);

    for fs in fontsizes.iter() {
        for (key, i) in (FIRST..).zip(0..COUNT) {
            let width = glyph_width(fs, key);
            // SAFETY: The module's contract; one store.
            unsafe { (*STRINGWIDTH_TABLE.get())[fs.index()][i] = width };
        }
    }
}

/// `GetCharacterWidth`: return width of character glyph.
#[expect(unsafe_code, reason = "reads the module's static")]
#[must_use]
pub fn get_character_width(size: FontSize, key: u32) -> u8 {
    // Use the cache if possible
    let index = key.wrapping_sub(FIRST) as usize;
    if index < COUNT {
        // SAFETY: The module's contract; one load.
        return unsafe { (*STRINGWIDTH_TABLE.get())[size.index()][index] };
    }

    glyph_width(size, key)
}

/// `GetDigitWidth`: return the maximum width of single digit.
#[must_use]
pub fn get_digit_width(size: FontSize) -> u8 {
    (b'0'..=b'9').fold(0, |width, c| {
        width.max(get_character_width(size, u32::from(c)))
    })
}

/// `GetBroadestDigit`: determine the broadest digits for guessing the maximum width of a n-digit
/// number. Returns the broadest digits, first which is not 0 (use this digit as first digit for
/// numbers with more than one digit.), second including 0 (use this digit for all digits, except
/// the first one; or for numbers with only one digit.)
pub(crate) fn get_broadest_digit(size: FontSize) -> (u8, u8) {
    let mut front = 0;
    let mut next = 0;
    let mut width = -1;
    for digit in (0..=9).rev() {
        let w = i32::from(get_character_width(size, u32::from(b'0' + digit)));
        if w <= width {
            continue;
        }

        width = w;
        next = digit;
        if digit != 0 {
            front = digit;
        }
    }
    (front, next)
}

/// `LoadStringWidthTable`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_string_width_table(fontsizes: FontSizes) {
    load_string_width_table(fontsizes);
}

/// `GetCharacterWidth`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_character_width(size: FontSize, key: u32) -> u8 {
    get_character_width(size, key)
}

/// `GetDigitWidth`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_digit_width(size: FontSize) -> u8 {
    get_digit_width(size)
}
