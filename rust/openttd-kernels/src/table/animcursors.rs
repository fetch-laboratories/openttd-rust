/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The animated cursors (`table/animcursors.h`). They consist of the number of sprites that are
//! displayed in a round-robin manner. Each sprite also has a time associated that indicates how
//! many ticks the corresponding sprite is to be displayed.

use crate::gfx_type::{AnimCursor, CursorID};
use crate::sprites::{
    SPR_CURSOR_BUILDSIGNALS_FIRST, SPR_CURSOR_BUILDSIGNALS_LAST, SPR_CURSOR_DEMOLISH_1,
    SPR_CURSOR_DEMOLISH_2, SPR_CURSOR_DEMOLISH_FIRST, SPR_CURSOR_DEMOLISH_LAST,
    SPR_CURSOR_LOWERLAND_1, SPR_CURSOR_LOWERLAND_FIRST, SPR_CURSOR_LOWERLAND_LAST,
    SPR_CURSOR_PICKSTATION_1, SPR_CURSOR_PICKSTATION_FIRST, SPR_CURSOR_PICKSTATION_LAST,
    SPR_CURSOR_RAISELAND_1, SPR_CURSOR_RAISELAND_FIRST, SPR_CURSOR_RAISELAND_LAST,
};

/// One element of an animated cursor.
const fn frame(sprite: CursorID, display_time: u8) -> AnimCursor {
    AnimCursor {
        sprite,
        display_time,
    }
}

/// Animated cursor elements for demolition
static DEMOLISH_ANIMCURSOR: [AnimCursor; 4] = [
    frame(SPR_CURSOR_DEMOLISH_FIRST, 8),
    frame(SPR_CURSOR_DEMOLISH_1, 8),
    frame(SPR_CURSOR_DEMOLISH_2, 8),
    frame(SPR_CURSOR_DEMOLISH_LAST, 8),
];

/// Animated cursor elements for lower land
static LOWER_LAND_ANIMCURSOR: [AnimCursor; 3] = [
    frame(SPR_CURSOR_LOWERLAND_FIRST, 10),
    frame(SPR_CURSOR_LOWERLAND_1, 10),
    frame(SPR_CURSOR_LOWERLAND_LAST, 29),
];

/// Animated cursor elements for raise land
static RAISE_LAND_ANIMCURSOR: [AnimCursor; 3] = [
    frame(SPR_CURSOR_RAISELAND_FIRST, 10),
    frame(SPR_CURSOR_RAISELAND_1, 10),
    frame(SPR_CURSOR_RAISELAND_LAST, 29),
];

/// Animated cursor elements for the goto icon
static ORDER_GOTO_ANIMCURSOR: [AnimCursor; 3] = [
    frame(SPR_CURSOR_PICKSTATION_FIRST, 10),
    frame(SPR_CURSOR_PICKSTATION_1, 10),
    frame(SPR_CURSOR_PICKSTATION_LAST, 29),
];

/// Animated cursor elements for the build signal icon
static BUILD_SIGNALS_ANIMCURSOR: [AnimCursor; 2] = [
    frame(SPR_CURSOR_BUILDSIGNALS_FIRST, 20),
    frame(SPR_CURSOR_BUILDSIGNALS_LAST, 20),
];

/// `_animcursors`: this is an array of all the animated cursor definitions we have above. This is
/// the only thing that is accessed directly from other files
pub(crate) static ANIMCURSORS: [&[AnimCursor]; 5] = [
    &DEMOLISH_ANIMCURSOR,
    &LOWER_LAND_ANIMCURSOR,
    &RAISE_LAND_ANIMCURSOR,
    &ORDER_GOTO_ANIMCURSOR,
    &BUILD_SIGNALS_ANIMCURSOR,
];
