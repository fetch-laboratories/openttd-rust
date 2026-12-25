/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to palettes (`palette_func.h`).

use crate::gfx_type::{Colours, PixelColour};

/// `DEFAULT_BRIGHTNESS`.
pub const DEFAULT_BRIGHTNESS: i32 = 128;

/// `IsValidColours`: checks if a `Colours` value is valid.
pub(crate) fn is_valid_colours(colours: Colours) -> bool {
    colours < Colours::COLOUR_END
}

/// `GREY_SCALE`: return the colour for a particular greyscale level.
const fn grey_scale(level: u8) -> PixelColour {
    PixelColour { p: level }
}

/// Black palette colour.
pub const PC_BLACK: PixelColour = grey_scale(1);
/// Grey palette colour.
pub const PC_GREY: PixelColour = grey_scale(10);
