/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file fontcache.h Functions to read fonts from files and cache them. */

#ifndef FONTCACHE_H
#define FONTCACHE_H

#include "gfx_type.h"
#include "spritecache_type.h"
#include "rust/fontcache_ffi.h"

/** Glyphs are characters from a font. */
typedef uint32_t GlyphID;
static const GlyphID SPRITE_GLYPH = 1U << 30;

/** The current font of a size, which Rust owns (`fontcache.rs`). */
class FontCache {
	static FontCache fonts[FS_END]; ///< The current font of each size.

protected:
	const FontSize fs; ///< The size of the font.

	constexpr FontCache(FontSize fs) : fs(fs) {}

public:
	virtual ~FontCache() = default;

	/**
	 * (Re)initialize the font cache related things, i.e. load the non-sprite fonts.
	 * @param fontsizes Font sizes to be initialised.
	 */
	static void LoadFontCaches(FontSizes fontsizes) { openttd_rust_load_font_caches(fontsizes.base()); }

	/**
	 * Clear cached information for the specified font caches.
	 * @param fontsizes Font sizes to clear.
	 */
	static void ClearFontCaches(FontSizes fontsizes) { openttd_rust_clear_font_caches(fontsizes.base()); }

	/**
	 * Do we need to draw a glyph shadow?
	 * @return True if it has to be done, otherwise false.
	 */
	bool GetDrawGlyphShadow() const { return openttd_rust_get_draw_glyph_shadow(this->fs) != 0; }

	/**
	 * Get the font cache of a given font size.
	 * @param fs The font size to look up.
	 * @return The font cache.
	 */
	static inline FontCache *Get(FontSize fs)
	{
		assert(fs < FS_END);
		return _current_fonts[fs].is_loaded ? &FontCache::fonts[fs] : nullptr;
	}
};

inline constinit FontCache FontCache::fonts[FS_END]{FS_NORMAL, FS_SMALL, FS_LARGE, FS_MONO};

#endif /* FONTCACHE_H */
