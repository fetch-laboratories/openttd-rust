/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file spritefontcache.h The sprite font of a size, which Rust owns (`fontcache/spritefontcache.rs`). */

#ifndef SPRITEFONTCACHE_H
#define SPRITEFONTCACHE_H

#include "../fontcache.h"

/** The sprite font of a size, also where another font is above it. */
class SpriteFontCache {
	FontSize fs; ///< The size of the font.
public:
	SpriteFontCache(FontSize fs) : fs(fs) {}
	GlyphID MapCharToGlyph(char32_t key) const { return openttd_rust_sprite_font_map_char_to_glyph(this->fs, key); }
};

#endif /* SPRITEFONTCACHE_H */
