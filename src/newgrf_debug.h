/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_debug.h Types related to NewGRF sprite picker debugging (kept for #736 fixtures). */

#ifndef NEWGRF_DEBUG_H
#define NEWGRF_DEBUG_H

#include "gfx_type.h"
#include "rust/call_ffi.h"
#include "rust/rust_vector.h"

/** Current state of spritepicker */
enum NewGrfDebugSpritePickerMode : uint8_t {
	SPM_NONE,
	SPM_WAIT_CLICK,
	SPM_REDRAW,
};

/* NewGrfDebugSpritePicker, the spritepicker of SpriteAligner. */
#include "abi-record-newgrf_debug.h"

extern "C" NewGrfDebugSpritePicker _newgrf_debug_sprite_picker; ///< Rust defines it (`newgrf_debug.rs`).

#endif /* NEWGRF_DEBUG_H */
