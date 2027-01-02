/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to palettes (`palette_func.h`).

use crate::gfx_type::{Colour, Colours, PixelColour};
use crate::palette::really_adjust_brightness;

/// `DEFAULT_BRIGHTNESS`.
pub const DEFAULT_BRIGHTNESS: u8 = 128;

/// `AdjustBrightness`: adjust brightness of colour.
#[inline]
pub(crate) fn adjust_brightness(colour: Colour, brightness: u8) -> Colour {
    // Shortcut for normal brightness
    if brightness == DEFAULT_BRIGHTNESS {
        return colour;
    }

    really_adjust_brightness(colour, brightness.into())
}

/// `GetColourBrightness`: get the brightness of a colour. This uses the maximum value of R, G or
/// B channel, instead of perceptual brightness.
#[inline]
pub(crate) fn get_colour_brightness(colour: Colour) -> u8 {
    match colour.r.max(colour.g).max(colour.b) {
        // Black pixel (8bpp or old 32bpp image), so use default value
        0 => DEFAULT_BRIGHTNESS,
        rgb_max => rgb_max,
    }
}

/// `IsValidColours`: checks if a `Colours` value is valid.
pub(crate) fn is_valid_colours(colours: Colours) -> bool {
    colours < Colours::COLOUR_END
}

/// `ColourShade`: the shades of a colour gradient, from the darkest.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColourShade(u8);
crate::enum_type::impl_underlying!(ColourShade, u8; to_underlying, from_underlying);
impl ColourShade {
    /// `SHADE_BEGIN`, which is `SHADE_DARKEST`.
    pub const SHADE_BEGIN: Self = Self(0);
    /// `SHADE_DARKEST`.
    pub const SHADE_DARKEST: Self = Self::SHADE_BEGIN;
    /// `SHADE_DARKER`.
    pub const SHADE_DARKER: Self = Self(1);
    /// `SHADE_DARK`.
    pub const SHADE_DARK: Self = Self(2);
    /// `SHADE_NORMAL`.
    pub const SHADE_NORMAL: Self = Self(3);
    /// `SHADE_LIGHT`.
    pub const SHADE_LIGHT: Self = Self(4);
    /// `SHADE_LIGHTER`.
    pub const SHADE_LIGHTER: Self = Self(5);
    /// `SHADE_LIGHTEST`.
    pub const SHADE_LIGHTEST: Self = Self(6);
    /// One past `SHADE_LIGHTEREST`.
    pub const SHADE_END: Self = Self(8);
}

/// `GREY_SCALE`: return the colour for a particular greyscale level.
#[must_use]
pub const fn grey_scale(level: u8) -> PixelColour {
    PixelColour { p: level }
}

/// Black palette colour.
pub const PC_BLACK: PixelColour = grey_scale(1);
/// Dark grey palette colour.
pub const PC_DARK_GREY: PixelColour = grey_scale(6);
/// Dark blue palette colour.
pub const PC_DARK_BLUE: PixelColour = PixelColour { p: 0x9D };
/// Almost-black blue palette colour.
pub const PC_VERY_DARK_BLUE: PixelColour = PixelColour { p: 0x9A };
/// Light blue palette colour.
pub const PC_LIGHT_BLUE: PixelColour = PixelColour { p: 0x98 };
/// Light yellow palette colour.
pub const PC_LIGHT_YELLOW: PixelColour = PixelColour { p: 0x44 };
/// Dark red palette colour.
pub const PC_DARK_RED: PixelColour = PixelColour { p: 0xB4 };
/// `PC_VERY_DARK_RED`: almost-black red palette colour.
pub const PC_VERY_DARK_RED: PixelColour = PixelColour { p: 0xB2 };
/// Red palette colour.
pub const PC_RED: PixelColour = PixelColour { p: 0xB8 };
/// Green palette colour.
pub const PC_GREEN: PixelColour = PixelColour { p: 0xD0 };
/// Grey palette colour.
pub const PC_GREY: PixelColour = grey_scale(10);
/// White palette colour.
pub const PC_WHITE: PixelColour = grey_scale(15);

/// Almost-black brown palette colour.
pub const PC_VERY_DARK_BROWN: PixelColour = PixelColour { p: 0x56 };

/// Orange palette colour.
pub const PC_ORANGE: PixelColour = PixelColour { p: 0xC2 };

/// Yellow palette colour.
pub const PC_YELLOW: PixelColour = PixelColour { p: 0xBF };
/// Almost-white yellow palette colour.
pub const PC_VERY_LIGHT_YELLOW: PixelColour = PixelColour { p: 0x45 };

/// Dark green palette colour for rough land.
pub const PC_ROUGH_LAND: PixelColour = PixelColour { p: 0x52 };
/// Dark green palette colour for grass land.
pub const PC_GRASS_LAND: PixelColour = PixelColour { p: 0x54 };
/// Brown palette colour for bare land.
pub const PC_BARE_LAND: PixelColour = PixelColour { p: 0x37 };
/// Pale green palette colour for rainforest.
pub const PC_RAINFOREST: PixelColour = PixelColour { p: 0x5C };
/// Light brown palette colour for fields.
pub const PC_FIELDS: PixelColour = PixelColour { p: 0x25 };
/// Green palette colour for trees.
pub const PC_TREES: PixelColour = PixelColour { p: 0x57 };
/// Dark blue palette colour for water.
pub const PC_WATER: PixelColour = PixelColour { p: 0xC9 };
