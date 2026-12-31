/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file sprite.h Base for drawing complex sprites. */

#ifndef SPRITE_H
#define SPRITE_H

#include "core/geometry_type.hpp"
#include "transparency.h"

#include "rust/call_ffi.h"
#include "table/sprites.h"

struct SpriteBounds {
	Coord3D<int8_t> origin; ///< Position of northern corner within tile.
	Coord3D<uint8_t> extent; ///< Size of bounding box.
	Coord3D<int8_t> offset; ///< Relative position of sprite from bounding box.
};

/* The following describes bunch of sprites to be drawn together in a single 3D
 * bounding box. Used especially for various multi-sprite buildings (like
 * depots or stations): */

/** A tile child sprite and palette to draw for stations etc, with 3D bounding box */
struct DrawTileSeqStruct : SpriteBounds {
	PalSpriteID image;
};

extern "C" PaletteID OPENTTD_RUST_CALL openttd_rust_get_colour_palette(Colours colour);

/**
 * Get recolour palette for a colour.
 * @param colour Colour.
 * @return Recolour palette.
 */
inline PaletteID GetColourPalette(Colours colour) { return openttd_rust_get_colour_palette(colour); }

#endif /* SPRITE_H */
