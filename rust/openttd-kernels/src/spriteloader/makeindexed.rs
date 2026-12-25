/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation for converting sprites from another source from 32bpp RGBA to indexed 8bpp
//! (`spriteloader/makeindexed.cpp`).

use crate::palette::{
    cur_palette_colour, get_nearest_colour_index, get_nearest_colour_reshade_index,
};
use crate::palette_func::{DEFAULT_BRIGHTNESS, adjust_brightness};
use crate::spriteloader::grf::{AvailableSprites, SpriteSource};
use crate::spriteloader::{CommonPixel, SpriteCollection};
use crate::zoom_type::ZoomLevels;

/// `Convert32bppTo8bpp`: convert in place a pixel of a 32bpp sprite to 8bpp.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the mean of three channels, as the original's `uint8_t` argument"
)]
fn convert_32bpp_to_8bpp(pixel: &mut CommonPixel) {
    if pixel.m != 0 {
        // Pixel has 8bpp mask, test if should be reshaded.
        let brightness = pixel.r.max(pixel.g).max(pixel.b);
        if brightness == 0 || brightness == DEFAULT_BRIGHTNESS {
            return;
        }

        // Update RGB component with reshaded palette colour, and enabled reshade.
        let c = adjust_brightness(cur_palette_colour(pixel.m), brightness);

        pixel.m = if (0xC6..0xCE).contains(&pixel.m) {
            // Dumb but simple brightness conversion.
            let sum = u16::from(c.r) + u16::from(c.g) + u16::from(c.b);
            get_nearest_colour_reshade_index((sum / 3) as u8)
        } else {
            get_nearest_colour_index(c.r, c.g, c.b)
        };
    } else if pixel.a < 128 {
        // Transparent pixel.
        pixel.m = 0;
    } else {
        // Find nearest match from palette.
        pixel.m = get_nearest_colour_index(pixel.r, pixel.g, pixel.b);
    }
}

/// `SpriteLoaderMakeIndexed::LoadSprite`: load the 32bpp sprites and convert them to 8bpp.
pub(crate) fn load_sprite(
    source: &SpriteSource,
    sprite: &mut SpriteCollection,
    avail: &mut AvailableSprites,
) -> ZoomLevels {
    let loaded = source.load_sprite(sprite, true, avail);

    for zoom in loaded.iter() {
        sprite[zoom]
            .pixels_mut()
            .iter_mut()
            .for_each(convert_32bpp_to_8bpp);
    }

    loaded
}
