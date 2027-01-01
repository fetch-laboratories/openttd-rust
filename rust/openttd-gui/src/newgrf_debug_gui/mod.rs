/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs for debugging `NewGRFs` (`newgrf_debug_gui.cpp`, `table/newgrf_debug_data.h`):
//! `NewGRFInspectWindow` and `SpriteAlignerWindow`.

mod data;
mod inspect;
mod sprite_aligner;

pub(crate) use inspect::{
    NEWGRF_INSPECT_CHAIN_DESC, NEWGRF_INSPECT_DESC, show_newgrf_inspect_window,
};
pub(crate) use sprite_aligner::{SPRITE_ALIGNER_DESC, show_sprite_aligner_window};
