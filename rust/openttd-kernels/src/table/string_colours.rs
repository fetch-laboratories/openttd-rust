/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The colour translation of GRF's strings (`table/string_colours.h`).

use crate::gfx_type::PixelColour;

/// `_string_colourmap`: colour mapping for `TextColour`. C++ reads it in place.
#[unsafe(export_name = "_string_colourmap")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
pub(crate) static STRING_COLOURMAP: [PixelColour; 17] = [
    PixelColour { p: 150 }, // TC_BLUE
    PixelColour { p: 12 },  // TC_SILVER
    PixelColour { p: 189 }, // TC_GOLD
    PixelColour { p: 184 }, // TC_RED
    PixelColour { p: 174 }, // TC_PURPLE
    PixelColour { p: 30 },  // TC_LIGHT_BROWN
    PixelColour { p: 195 }, // TC_ORANGE
    PixelColour { p: 209 }, // TC_GREEN
    PixelColour { p: 68 },  // TC_YELLOW
    PixelColour { p: 95 },  // TC_DARK_GREEN
    PixelColour { p: 79 },  // TC_CREAM
    PixelColour { p: 116 }, // TC_BROWN
    PixelColour { p: 15 },  // TC_WHITE
    PixelColour { p: 152 }, // TC_LIGHT_BLUE
    PixelColour { p: 6 },   // TC_GREY
    PixelColour { p: 133 }, // TC_DARK_BLUE
    PixelColour { p: 1 },   // TC_BLACK
];
