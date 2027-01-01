/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of palettes (`palette.cpp`): the current palette and its animation, the nearest colour
//! of the fixed palette, the adjustment of a colour's brightness and the colour gradients.
//!
//! Contract: the lookup tables and the gradients are used under the game-state mutex or at
//! startup. The current palette changes under [`PALETTE_MUTEX`] too, because the video driver
//! copies it on the drawing thread without the game-state mutex. The other readers of the current
//! palette take no lock, as in the original.

use crate::bitmath_func::gb_u64;
use crate::blitter::{BlitterKind, PaletteAnimation, get_current_blitter};
use crate::game_state::GameState;
use crate::gfx_type::{
    Colour, Colours, PALETTE_ANIM_SIZE, PALETTE_ANIM_START, Palette, PixelColour, TextColour,
};
use crate::landscape_type::LandscapeType;
use crate::palette_func::{ColourShade, DEFAULT_BRIGHTNESS};
use crate::services_assert::native_assert;
use crate::settings_type::settings_game;
use crate::table::palettes::{
    EPV_CYCLES_DARK_WATER, EPV_CYCLES_FIZZY_DRINK, EPV_CYCLES_GLITTER_WATER, EPV_CYCLES_LIGHTHOUSE,
    EPV_CYCLES_OIL_REFINERY, EXTRA_PALETTE_VALUES, PALETTE,
};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// `_cur_palette`: current palette. C++ reads it in place.
#[unsafe(export_name = "_cur_palette")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static CUR_PALETTE: GameState<Palette> = GameState::new(Palette {
    palette: [Colour::new(0, 0, 0, 0); 256],
    first_dirty: 0,
    count_dirty: 0,
});

/// The address of `_cur_palette`, of which a reader loads one field at a time.
pub(crate) const fn cur_palette() -> *mut Palette {
    CUR_PALETTE.get()
}

/// The colour at an index of `_cur_palette`.
#[expect(unsafe_code, reason = "one load of the current palette")]
pub(crate) fn cur_palette_colour(index: u8) -> Colour {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { (*cur_palette()).palette[usize::from(index)] }
}

/// `_palette_mutex`: to coordinate access to `_cur_palette`. It holds what only the animation uses,
/// `palette_animation_counter`: animation counter for the palette animation.
static PALETTE_MUTEX: Mutex<i32> = Mutex::new(0);

/// Take [`PALETTE_MUTEX`] and the palette it coordinates, to change its colours. Only for a caller that
/// also excludes the palette's other readers: under the game-state mutex or at startup.
#[expect(unsafe_code, reason = "borrows the palette its mutex protects")]
fn lock_palette<'a>() -> (MutexGuard<'a, i32>, &'a mut Palette) {
    let guard = PALETTE_MUTEX.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: This function's callers exclude the readers without the mutex, which are on the game
    // thread, and the mutex excludes `copy_palette`. They end the borrow before they release it.
    (guard, unsafe { &mut *cur_palette() })
}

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
fn find_nearest(indices: impl Iterator<Item = u8>, r: u8, g: u8, b: u8) -> u8 {
    let mut best_index = 0;
    let mut best_distance = u32::MAX;

    for i in indices {
        let distance = calculate_colour_distance(PALETTE.palette[usize::from(i)], r, g, b);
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

/// `GfxInitPalettes`.
pub(crate) fn gfx_init_palettes() {
    let (mut counter, current) = lock_palette();
    current.clone_from(&PALETTE);
    animate(&mut counter, current);
}

/// `CopyPalette`: copy the current palette if the palette was updated.
///
/// Used by video-driver to get a current up-to-date version of the palette, to avoid two threads
/// accessing the same piece of memory (with a good chance one is already updating the palette while
/// the other is drawing based on it). `force_copy` ignores whether there is an update for the
/// palette. True iff a copy was done.
///
/// The game thread can read the colours meanwhile, so this takes no reference to the palette.
#[expect(
    unsafe_code,
    reason = "loads and stores of the current palette's fields"
)]
pub(crate) fn copy_palette(local_palette: &mut Palette, force_copy: bool) -> bool {
    let _guard = PALETTE_MUTEX.lock().unwrap_or_else(PoisonError::into_inner);
    let current = cur_palette();

    // SAFETY: The mutex excludes every writer, and only its holders use the dirty range.
    let count_dirty = unsafe { (*current).count_dirty };
    if !force_copy && count_dirty == 0 {
        return false;
    }

    // SAFETY: As above. The load of the colours is one of several at a time at most.
    unsafe {
        local_palette.palette = (*current).palette;
        local_palette.first_dirty = (*current).first_dirty;
        local_palette.count_dirty = count_dirty;
        (*current).count_dirty = 0;
    }

    if force_copy {
        local_palette.first_dirty = 0;
        local_palette.count_dirty = 256;
    }

    true
}

/// `EXTR`, and `EXTR2` for the complement of the counter: the position in a cycle of `q` colours.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's `uint16_t` of the product"
)]
fn extr(counter: i32, p: i32, q: usize) -> usize {
    (usize::from(counter.wrapping_mul(p) as u16) * q) >> 16
}

/// The colours of a cycle, from the one at `start` around to the one before it.
fn cycle(colours: &[Colour], start: usize) -> impl Iterator<Item = Colour> {
    let (before, after) = colours.split_at(start);
    after.iter().chain(before).copied()
}

/// The red of the radio tower's light at a point of its blinking.
const fn radio_tower_red(i: u8) -> u8 {
    if i < 0x3f {
        255
    } else if i < 0x4A || i >= 0x75 {
        128
    } else {
        20
    }
}

/// `DoPaletteAnimations`.
pub(crate) fn do_palette_animations() {
    let (mut counter, current) = lock_palette();
    animate(&mut counter, current);
}

/// `DoPaletteAnimations` with the mutex held, which `GfxInitPalettes` already has.
#[expect(
    clippy::cast_sign_loss,
    reason = "the original's `uint8_t i` of the counter"
)]
fn animate(palette_animation_counter: &mut i32, current: &mut Palette) {
    *palette_animation_counter = palette_animation_counter.wrapping_add(8);

    // Animation counter for the palette animation.
    let is_animated = get_current_blitter()
        .and_then(BlitterKind::blitter)
        .is_none_or(|blitter| blitter.use_palette_animation() != PaletteAnimation::None);
    let counter = if is_animated {
        *palette_animation_counter
    } else {
        0
    };

    let ev = &EXTRA_PALETTE_VALUES;
    let (dark_water, glitter_water) =
        if settings_game().game_creation.landscape.get() == LandscapeType::Toyland {
            (&ev.dark_water_toyland, &ev.glitter_water_toyland)
        } else {
            (&ev.dark_water, &ev.glitter_water)
        };
    let blinking = ((counter >> 1) & 0x7F) as u8;

    // Fizzy Drink bubbles animation
    let animation = cycle(&ev.fizzy_drink, extr(!counter, 512, EPV_CYCLES_FIZZY_DRINK))
        // Oil refinery fire animation
        .chain(cycle(
            &ev.oil_refinery,
            extr(!counter, 512, EPV_CYCLES_OIL_REFINERY),
        ))
        // Radio tower blinking
        .chain([blinking, blinking ^ 0x40].map(|i| Colour::new(radio_tower_red(i), 0, 0, 0xFF)))
        // Handle lighthouse and stadium animation
        .chain(cycle(
            &ev.lighthouse,
            extr(counter, 256, EPV_CYCLES_LIGHTHOUSE),
        ))
        // Dark blue water
        .chain(cycle(dark_water, extr(counter, 320, EPV_CYCLES_DARK_WATER)))
        // Glittery water
        .chain(cycle(glitter_water, extr(counter, 128, EPV_CYCLES_GLITTER_WATER)).step_by(3));

    // The old value of each colour is compared with the work on the current palette, to see if there
    // has been any changes
    let current_palette =
        &mut current.palette[usize::from(PALETTE_ANIM_START)..][..usize::from(PALETTE_ANIM_SIZE)];
    let mut is_changed = false;
    for (colour, animated) in current_palette.iter_mut().zip(animation) {
        is_changed |= *colour != animated;
        *colour = animated;
    }

    if is_animated && current.count_dirty == 0 && is_changed {
        // Did we changed anything on the palette? Seems so.  Mark it as dirty
        current.first_dirty = PALETTE_ANIM_START.into();
        current.count_dirty = PALETTE_ANIM_SIZE.into();
    }
}

/// The default `threshold` of [`get_contrast_colour`], 50%.
pub const CONTRAST_THRESHOLD: u8 = 128;

/// `GetContrastColour`: determine a contrasty text colour for a coloured background.
///
/// `threshold` is the background colour brightness threshold below which the background is
/// considered dark and `TC_WHITE` is returned, range: 0 - 255. `TC_BLACK` or `TC_WHITE` depending on
/// what gives a better contrast.
#[must_use]
pub fn get_contrast_colour(background: PixelColour, threshold: u8) -> TextColour {
    let c = cur_palette_colour(background.p);
    let square = |channel: u8| u32::from(channel) * u32::from(channel);
    // Compute brightness according to http://www.w3.org/TR/AERT#color-contrast.
    // The following formula computes 1000 * brightness^2, with brightness being in range 0 to 255.
    let sq1000_brightness = square(c.r) * 299 + square(c.g) * 587 + square(c.b) * 114;
    // Compare with threshold brightness which defaults to 128 (50%)
    if sq1000_brightness < square(threshold) * 1000 {
        TextColour::TC_WHITE
    } else {
        TextColour::TC_BLACK
    }
}

/// `ColourGradients::gradient`: lookup table of colour shades for all 16 colour gradients. 8 colours
/// per gradient from darkest (0) to lightest (7).
static GRADIENT: GameState<
    [[PixelColour; ColourShade::SHADE_END.to_underlying() as usize];
        Colours::COLOUR_END.to_underlying() as usize],
> = GameState::new([[PixelColour { p: 0 }; _]; _]);

/// The place in the table of a colour's shade.
#[expect(unsafe_code, reason = "a place in the static table")]
fn gradient_entry(colour: Colours, shade: ColourShade) -> *mut PixelColour {
    let colour = usize::from(colour.to_underlying() % Colours::COLOUR_END.to_underlying());
    let shade = usize::from(shade.to_underlying() % ColourShade::SHADE_END.to_underlying());
    // SAFETY: The module's contract; both indices are inside their arrays.
    unsafe { &raw mut (*GRADIENT.get())[colour][shade] }
}

/// `GetColourGradient`: get colour gradient palette index of a colour at a shade level from 1 to 7.
#[expect(unsafe_code, reason = "loads one entry of the static table")]
#[must_use]
pub fn get_colour_gradient(colour: Colours, shade: ColourShade) -> PixelColour {
    // SAFETY: The module's contract.
    unsafe { gradient_entry(colour, shade).read() }
}

/// `CopyPalette` for C++.
///
/// # Safety
/// `local_palette` is the caller's live palette, and not the current one.
#[expect(unsafe_code, reason = "a C ABI export that fills its record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_copy_palette(
    local_palette: *mut Palette,
    force_copy: u8,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(copy_palette(
        unsafe { &mut *local_palette },
        force_copy != 0,
    ))
}

/// [`gfx_init_palettes`] for C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gfx_init_palettes() {
    gfx_init_palettes();
}

/// `GetContrastColour` for C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_contrast_colour(background: u8, threshold: u8) -> u16 {
    get_contrast_colour(PixelColour { p: background }, threshold).to_underlying()
}

/// `GetColourGradient`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_colour_gradient(colour: Colours, shade: ColourShade) -> u8 {
    get_colour_gradient(colour, shade).p
}

/// `SetColourGradient`: set colour gradient palette index of a colour at a shade level from 1 to 7.
#[expect(unsafe_code, reason = "stores one entry of the module's static")]
pub(crate) fn set_colour_gradient(colour: Colours, shade: ColourShade, palette_index: PixelColour) {
    native_assert!(colour < Colours::COLOUR_END);
    native_assert!(shade < ColourShade::SHADE_END);
    // SAFETY: The module's contract.
    unsafe { gradient_entry(colour, shade).write(palette_index) };
}

/// `SetColourGradient` for C++.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_colour_gradient(
    colour: Colours,
    shade: ColourShade,
    palette_index: u8,
) {
    set_colour_gradient(colour, shade, PixelColour { p: palette_index });
}

#[cfg(test)]
pub(crate) mod tests;
