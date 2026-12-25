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
#include "rust/string_services.h"

/** Glyphs are characters from a font. */
typedef uint32_t GlyphID;
static const GlyphID SPRITE_GLYPH = 1U << 30;

/** The current font of a size, which Rust owns (`fontcache.rs`). */
class FontCache {
	static FontCache fonts[FS_END]; ///< The current font of each size.

protected:
	const FontSize fs; ///< The size of the font.

	constexpr FontCache(FontSize fs) : fs(fs) {}

	/** The measures of the current font. */
	const CurrentFont &Current() const { return _current_fonts[this->fs]; }

public:
	virtual ~FontCache() = default;

	/** Free everything allocated w.r.t. fonts. */
	static void UninitializeFontCaches() { openttd_rust_uninitialize_font_caches(); }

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

	/** Default unscaled font heights. */
	static constexpr int DEFAULT_FONT_HEIGHT[FS_END] = {10, 6, 18, 10};

	static int GetDefaultFontHeight(FontSize fs) { return FontCache::DEFAULT_FONT_HEIGHT[fs]; }

	/**
	 * Get the FontSize of the font.
	 * @return The FontSize.
	 */
	inline FontSize GetSize() const { return this->fs; }

	/**
	 * Get the height of the font.
	 * @return The height of the font.
	 */
	inline int GetHeight() const { return this->Current().metrics.height; }

	/**
	 * Get the ascender value of the font.
	 * @return The ascender value of the font.
	 */
	inline int GetAscender() const { return this->Current().metrics.ascender; }

	/**
	 * Get the descender value of the font.
	 * @return The descender value of the font.
	 */
	inline int GetDescender() const { return this->Current().metrics.descender; }

	/**
	 * Get the nominal font size of the font.
	 * @return The nominal font size.
	 */
	inline int GetFontSize() const { return this->Current().metrics.font_size; }

	/**
	 * Get the glyph (sprite) of the given key.
	 * @param key The key to look up.
	 * @return The sprite.
	 */
	const Sprite *GetGlyph(GlyphID key) const { return openttd_rust_get_glyph(this->fs, key); }

	/**
	 * Get the width of the glyph with the given key.
	 * @param key The key to look up.
	 * @return The width.
	 */
	uint GetGlyphWidth(GlyphID key) const { return openttd_rust_get_glyph_width(this->fs, key); }

	/**
	 * Do we need to draw a glyph shadow?
	 * @return True if it has to be done, otherwise false.
	 */
	bool GetDrawGlyphShadow() const { return openttd_rust_get_draw_glyph_shadow(this->fs) != 0; }

	/**
	 * Map a character into a glyph.
	 * @param key The character.
	 * @param fallback Allow fallback to the parent font.
	 * @return The glyph ID used to draw the character.
	 */
	GlyphID MapCharToGlyph(char32_t key, bool fallback = true) const { return openttd_rust_map_char_to_glyph(this->fs, key, fallback); }

	/**
	 * Get the native OS font handle, if there is one.
	 * @return Opaque OS font handle.
	 */
	const void *GetOSHandle() const { return openttd_rust_get_font_os_handle(this->fs); }

	/**
	 * Get the name of this font.
	 * @return The name of the font.
	 */
	std::string GetFontName() const
	{
		std::string name;
		openttd_rust_get_font_name(this->fs, RustStringAppend, &name);
		return name;
	}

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

	/**
	 * Check whether the font cache has a parent.
	 */
	inline bool HasParent() const { return this->Current().has_parent; }

	/**
	 * Is this a built-in sprite font?
	 */
	inline bool IsBuiltInFont() const { return !this->Current().has_parent; }
};

inline constinit FontCache FontCache::fonts[FS_END]{FS_NORMAL, FS_SMALL, FS_LARGE, FS_MONO};

/** Get the Sprite for a glyph */
inline const Sprite *GetGlyph(FontSize size, char32_t key)
{
	FontCache *fc = FontCache::Get(size);
	return fc->GetGlyph(fc->MapCharToGlyph(key));
}

/** Get the width of a glyph */
inline uint GetGlyphWidth(FontSize size, char32_t key)
{
	FontCache *fc = FontCache::Get(size);
	return fc->GetGlyphWidth(fc->MapCharToGlyph(key));
}

inline bool GetDrawGlyphShadow(FontSize size)
{
	return FontCache::Get(size)->GetDrawGlyphShadow();
}

/**
 * Get the settings of a given font size.
 * @param fs The font size to look up.
 * @return The settings.
 */
inline FontCacheSubSetting *GetFontCacheSubSetting(FontSize fs)
{
	switch (fs) {
		default: NOT_REACHED();
		case FS_SMALL:  return &_fcsettings.small;
		case FS_NORMAL: return &_fcsettings.medium;
		case FS_LARGE:  return &_fcsettings.large;
		case FS_MONO:   return &_fcsettings.mono;
	}
}

/** Check if a glyph should be rendered with anti-aliasing. */
inline bool GetFontAAState() { return openttd_rust_get_font_aa_state() != 0; }

void SetFont(FontSize fontsize, const std::string &font, uint size);

/** Initialize the glyph map. */
inline void InitializeUnicodeGlyphMap() { openttd_rust_initialize_unicode_glyph_map(); }

#endif /* FONTCACHE_H */
