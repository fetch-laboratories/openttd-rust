/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file truetypefontcache.h What the platforms' own font classes build on; Rust keeps their glyphs (`fontcache/truetypefontcache.rs`). */

#ifndef TRUETYPEFONTCACHE_H
#define TRUETYPEFONTCACHE_H

#include "../fontcache.h"
#include "../provider_manager.h"
#include "spritefontcache.h"


static const int MAX_FONT_SIZE = 72; ///< Maximum font size.

static const uint8_t FACE_COLOUR = 1;
static const uint8_t SHADOW_COLOUR = 2;

/** Font cache for fonts that are based on a TrueType font. */
class TrueTypeFontCache : public FontCache {
	SpriteFontCache sprite_font; ///< The font below this one.

protected:
	static constexpr int MAX_GLYPH_DIM = 256;          ///< Maximum glyph dimensions.
	static constexpr uint MAX_FONT_MIN_REC_SIZE = 20u; ///< Upper limit for the recommended font size in case a font file contains nonsensical values.

	const SpriteFontCache *const parent = &this->sprite_font; ///< The parent of this font cache.
	int height = 0; ///< The height of the font.
	int ascender = 0; ///< The ascender value of the font.
	int descender = 0; ///< The descender value of the font.
	int req_size = 0; ///< Requested font size.
	int used_size = 0; ///< Used font size.

	/** Container for information about a glyph. */
	struct GlyphEntry {
		std::unique_ptr<std::byte[]> data; ///< The loaded sprite.
		uint8_t width = 0; ///< The width of the glyph.

		Sprite *GetSprite() { return reinterpret_cast<Sprite *>(data.get()); }
	};

	/** Keep the glyph just made for #Render. */
	GlyphEntry &SetGlyphPtr(GlyphID, GlyphEntry &&glyph) { return this->rendered = std::move(glyph); }

	virtual const Sprite *InternalGetGlyph(GlyphID key, bool aa) = 0;

private:
	GlyphEntry rendered; ///< The glyph just made.

public:
	/**
	 * Create a new TrueTypeFontCache.
	 * @param fs     The font size that is going to be cached.
	 * @param pixels The number of pixels this font should be high.
	 */
	TrueTypeFontCache(FontSize fs, int pixels) : FontCache(fs), sprite_font(fs), req_size(pixels) {}

	/** The measures of this font. */
	FontMetrics GetMetrics() const { return {this->height, this->ascender, this->descender, this->used_size}; }

	/** Make a glyph, whose data the caller owns. */
	GlyphEntry Render(GlyphID key, bool aa)
	{
		this->InternalGetGlyph(key, aa);
		return std::move(this->rendered);
	}

	/** Rust clears the glyphs and the layout. */
	virtual void ClearFontCache() {}
	virtual GlyphID MapCharToGlyph(char32_t key, bool fallback = true) = 0;
	virtual const void *GetOSHandle() { return nullptr; }
	virtual std::string GetFontName() = 0;
	virtual bool IsBuiltInFont() { return false; }
};

/** The search for missing glyphs (`strings/glyphs.rs`), as a platform's search for a fallback font calls it. */
class MissingGlyphSearcher {
	const void *searcher; ///< Rust's searcher.
public:
	explicit MissingGlyphSearcher(const void *searcher) : searcher(searcher) {}
	bool Monospace();
	void SetFontNames(FontCacheSettings *settings, std::string_view font_name, const void *os_data = nullptr);
	bool FindMissingGlyphs();
};

uint GetFontCacheFontSize(FontSize fs);
std::string GetFontCacheFontName(FontSize fs);

/** Different types of font that can be loaded. */
enum class FontType : uint8_t {
	Sprite, ///< Bitmap sprites from GRF files.
	TrueType, ///< Scalable TrueType fonts.
};

/** Factory for FontCaches. */
class FontCacheFactory : public BaseProvider<FontCacheFactory> {
public:
	FontCacheFactory(std::string_view name, std::string_view description) : BaseProvider<FontCacheFactory>(name, description)
	{
		ProviderManager<FontCacheFactory>::Register(*this);
	}

	virtual ~FontCacheFactory()
	{
		ProviderManager<FontCacheFactory>::Unregister(*this);
	}

	virtual std::unique_ptr<FontCache> LoadFont(FontSize fs, FontType fonttype) const = 0;
	virtual bool FindFallbackFont(struct FontCacheSettings *settings, const std::string &language_isocode, class MissingGlyphSearcher *callback) const = 0;
};

class FontProviderManager : ProviderManager<FontCacheFactory> {
public:
	static std::unique_ptr<FontCache> LoadFont(FontSize fs, FontType fonttype);
	static bool FindFallbackFont(FontCacheSettings *settings, const std::string &language_isocode, MissingGlyphSearcher *callback);
};

#endif /* TRUETYPEFONTCACHE_H */
