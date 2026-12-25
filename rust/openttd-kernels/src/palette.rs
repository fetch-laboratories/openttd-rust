/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The colour functions of `palette.cpp`: the nearest colour of the fixed palette and the
//! adjustment of a colour's brightness. The current palette and its animation are still C++.
//!
//! Contract: the fixed palette, `_palette` of `table/palettes.h`, is bound for the process
//! before `main` and never changes. The lookup tables are filled under the game-state mutex.

use crate::bitmath_func::gb_u64;
use crate::game_state::{GameState, ServiceSlot};
use crate::gfx_type::{Colour, Palette};
use crate::palette_func::DEFAULT_BRIGHTNESS;

static PALETTE: ServiceSlot<Palette> = ServiceSlot::null();

/// `PALETTE_BITS` reduces the bits-per-channel of 32bpp graphics data to allow faster palette
/// lookups from a smaller lookup table.
///
/// 6 bpc is chosen as this results in a palette lookup table of 256KiB with adequate fidelity.
/// In contrast, a 5 bpc lookup table would be 32KiB, and 7 bpc would be 2MiB.
///
/// Values in the table are filled as they are first encountered -- larger lookup table means
/// more colour distance calculations, and is therefore slower.
const PALETTE_BITS: u32 = 6;
const PALETTE_SHIFT: u32 = 8 - PALETTE_BITS;
const PALETTE_BITS_MASK: u8 = ((1 << PALETTE_BITS) - 1) << PALETTE_SHIFT;
const PALETTE_BITS_OR: u8 = 1 << (PALETTE_SHIFT - 1);

/// Palette lookup table.
static PALETTE_LOOKUP: GameState<[u8; 1 << (PALETTE_BITS * 3)]> =
    GameState::new([0; 1 << (PALETTE_BITS * 3)]);
/// Reshade lookup table.
static RESHADE_LOOKUP: GameState<[u8; 1 << PALETTE_BITS]> = GameState::new([0; 1 << PALETTE_BITS]);

/// `CrunchColour`: reduce bits per channel to `PALETTE_BITS`, and place value in the middle of
/// the reduced range. This is to counteract the information lost between bright and dark
/// pixels, e.g if `PALETTE_BITS` was 2:
///
/// ```text
///    0 -  63 ->  32
///   64 - 127 ->  96
///  128 - 191 -> 160
///  192 - 255 -> 224
/// ```
const fn crunch_colour(c: u8) -> u8 {
    (c & PALETTE_BITS_MASK) | PALETTE_BITS_OR
}

/// `CalculateColourDistance`: calculate distance between two colours.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original returns the `double` as `uint`"
)]
fn calculate_colour_distance(col1: Colour, r2: u8, g2: u8, b2: u8) -> u32 {
    // Euclidean colour distance for sRGB based on https://en.wikipedia.org/wiki/Color_difference#sRGB
    let r = i32::from(col1.r) - i32::from(r2);
    let g = i32::from(col1.g) - i32::from(g2);
    let b = i32::from(col1.b) - i32::from(b2);

    let avgr = i32::midpoint(i32::from(col1.r), i32::from(r2));
    let red = (2.0 + f64::from(avgr) / 256.0) * f64::from(r) * f64::from(r);
    let green = f64::from(4 * g * g);
    let blue = (2.0 + f64::from(255 - avgr) / 256.0) * f64::from(b) * f64::from(b);
    (red + green + blue) as u32
}

// Palette indexes for conversion. See docs/palettes/palette_key.png
/// Palette index of start of company colour remap area.
const PALETTE_INDEX_CC_START: u8 = 198;
/// Palette index of end of company colour remap area.
const PALETTE_INDEX_CC_END: u8 = PALETTE_INDEX_CC_START + 8;
/// Palette index of start of defined palette.
const PALETTE_INDEX_START: u8 = 1;
/// Palette index of end of defined palette.
const PALETTE_INDEX_END: u8 = 215;

/// The first of `indices` whose colour is nearest to the given one.
#[expect(unsafe_code, reason = "reads the bound palette")]
fn find_nearest(indices: impl Iterator<Item = u8>, r: u8, g: u8, b: u8) -> u8 {
    // SAFETY: The module's contract.
    let palette = unsafe { PALETTE.table() };
    let mut best_index = 0;
    let mut best_distance = u32::MAX;

    for i in indices {
        let distance = calculate_colour_distance(palette.palette[usize::from(i)], r, g, b);
        if distance < best_distance {
            best_index = i;
            best_distance = distance;
        }
    }
    best_index
}

/// `FindNearestColourIndex`: find nearest colour palette index for a 32bpp pixel.
fn find_nearest_colour_index(r: u8, g: u8, b: u8) -> u8 {
    // There's a hole in the palette reserved for company colour remaps.
    let indices = (PALETTE_INDEX_START..PALETTE_INDEX_CC_START)
        .chain(PALETTE_INDEX_CC_END..PALETTE_INDEX_END);
    find_nearest(
        indices,
        crunch_colour(r),
        crunch_colour(g),
        crunch_colour(b),
    )
}

/// `FindNearestColourReshadeIndex`: find nearest company colour palette index for a brightness
/// level.
fn find_nearest_colour_reshade_index(b: u8) -> u8 {
    let b = crunch_colour(b);
    find_nearest(PALETTE_INDEX_CC_START..PALETTE_INDEX_CC_END, b, b, b)
}

/// The entry at `key` of `table`, found first if it is not already there.
#[expect(unsafe_code, reason = "reads and fills the static lookup table")]
fn lookup<const N: usize>(table: &GameState<[u8; N]>, key: usize, find: impl FnOnce() -> u8) -> u8 {
    // SAFETY: The module's contract serializes the table; `find` does not use it.
    let entry = unsafe { &mut (*table.get())[key] };
    if *entry == 0 {
        *entry = find();
    }
    *entry
}

/// `GetNearestColourIndex`: get nearest colour palette index from an RGB colour. A search is
/// performed if this colour is not already in the lookup table.
#[must_use]
pub fn get_nearest_colour_index(r: u8, g: u8, b: u8) -> u8 {
    let key = usize::from(r >> PALETTE_SHIFT)
        | usize::from(g >> PALETTE_SHIFT) << PALETTE_BITS
        | usize::from(b >> PALETTE_SHIFT) << (PALETTE_BITS * 2);
    lookup(&PALETTE_LOOKUP, key, || find_nearest_colour_index(r, g, b))
}

/// `GetNearestColourReshadeIndex`: get nearest colour palette index from a brightness level. A
/// search is performed if this brightness level is not already in the lookup table.
#[must_use]
pub fn get_nearest_colour_reshade_index(b: u8) -> u8 {
    let key = usize::from(b >> PALETTE_SHIFT);
    lookup(&RESHADE_LOOKUP, key, || {
        find_nearest_colour_reshade_index(b)
    })
}

/// `ReallyAdjustBrightness`: adjust brightness of colour.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's 9-bit fields, and its `int` factor as `uint64_t`"
)]
pub fn really_adjust_brightness(colour: Colour, brightness: i32) -> Colour {
    if brightness == i32::from(DEFAULT_BRIGHTNESS) {
        return colour;
    }

    let combined = (u64::from(colour.r) << 32) | (u64::from(colour.g) << 16) | u64::from(colour.b);
    let combined = combined.wrapping_mul(i64::from(brightness) as u64);

    let (r, g, b) = (
        gb_u64(combined, 39, 9) as u16,
        gb_u64(combined, 23, 9) as u16,
        gb_u64(combined, 7, 9) as u16,
    );

    if combined & 0x8000_8000_8000 == 0 {
        return Colour::new(r as u8, g as u8, b as u8, colour.a);
    }

    // Sum overbright
    let over = |channel: u16| channel.saturating_sub(255);
    // Reduce overbright strength
    let ob = i32::from((over(r) + over(g) + over(b)) / 2);
    let brighten = |channel: u16| {
        let channel = i32::from(channel);
        if channel >= 255 {
            255
        } else {
            (channel + ob * (255 - channel) / 256).min(255) as u8
        }
    };
    Colour::new(brighten(r), brighten(g), brighten(b), colour.a)
}

/// Bind the fixed palette.
///
/// # Safety
/// `palette` lives for the process and never changes.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_palette_bind(palette: *const Palette) {
    PALETTE.exchange(palette);
}

/// [`get_nearest_colour_index`] for C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_nearest_colour_index(r: u8, g: u8, b: u8) -> u8 {
    get_nearest_colour_index(r, g, b)
}

/// [`get_nearest_colour_reshade_index`] for C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_nearest_colour_reshade_index(b: u8) -> u8 {
    get_nearest_colour_reshade_index(b)
}

/// [`really_adjust_brightness`] for C++, on the colours' data.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_really_adjust_brightness(colour: u32, brightness: i32) -> u32 {
    really_adjust_brightness(Colour::from_data(colour), brightness).data()
}

#[cfg(test)]
pub(crate) mod tests;
