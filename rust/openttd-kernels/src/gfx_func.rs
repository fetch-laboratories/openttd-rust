/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The width of characters (`gfx.cpp`, `gfx_func.h`), which text layout and the windows measure
//! with.
//!
//! Contract: as the font caches', [`crate::fontcache`].

use crate::fontcache::clear_font_caches;
use crate::fontcache::truetypefontcache::{get_glyph_width, map_char_to_glyph};
use crate::game_state::GameState;
use crate::gfx_type::{FontSize, FontSizes, Support8bpp};

/// `_fullscreen`, which C++ reads and writes in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_fullscreen")]
pub(crate) static FULLSCREEN: GameState<bool> = GameState::new(false);
/// `_support8bpp`, which C++ reads in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_support8bpp")]
pub(crate) static SUPPORT8BPP: GameState<Support8bpp> = GameState::new(Support8bpp::S8BPP_NONE);
/// `_gui_scale_cfg`: GUI scale in config, which C++ reads and writes in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_gui_scale_cfg")]
pub(crate) static GUI_SCALE_CFG: GameState<i32> = GameState::new(0);

/// `_support8bpp`; one field-sized load.
#[expect(unsafe_code, reason = "a load of the serialized global")]
pub(crate) fn support8bpp() -> Support8bpp {
    // SAFETY: Game state is serialized, and only the settings store to it.
    unsafe { SUPPORT8BPP.get().read() }
}

/// `_support8bpp = value`.
#[cfg(test)]
#[expect(unsafe_code, reason = "a store of the serialized global")]
pub(crate) fn set_support8bpp(value: Support8bpp) {
    // SAFETY: As `support8bpp`.
    unsafe { SUPPORT8BPP.get().write(value) };
}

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
pub(crate) fn get_character_width(size: FontSize, key: u32) -> u8 {
    // Use the cache if possible
    let index = key.wrapping_sub(FIRST) as usize;
    if index < COUNT {
        // SAFETY: The module's contract; one load.
        return unsafe { (*STRINGWIDTH_TABLE.get())[size.index()][index] };
    }

    glyph_width(size, key)
}

/// `GetDigitWidth`: return the maximum width of single digit.
fn get_digit_width(size: FontSize) -> u8 {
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
