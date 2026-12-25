/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file native_fontcache.cpp The platform's own fonts, as the table through which Rust calls them. */

#include "../stdafx.h"
#include "truetypefontcache.h"
#include "../rust/fontcache_table.h"
#include "../rust/service_table_check.hpp"
#include "../rust/string_services.h"

#include "../safeguards.h"

/**
 * Try loading a font with any fontcache factory.
 * @param fs Font size to load.
 * @param fonttype Font type requested.
 * @return FontCache of the font if loaded, or nullptr.
 */
/* static */ std::unique_ptr<FontCache> FontProviderManager::LoadFont(FontSize fs, FontType fonttype)
{
	for (auto &provider : FontProviderManager::GetProviders()) {
		auto fc = provider->LoadFont(fs, fonttype);
		if (fc != nullptr) return fc;
	}

	return nullptr;
}

/**
 * We would like to have a fallback font as the current one
 * doesn't contain all characters we need.
 * This function must set all fonts of settings.
 * @param settings the settings to overwrite the fontname of.
 * @param language_isocode the language, e.g. en_GB.
 * @param callback The function to call to check for missing glyphs.
 * @return true if a font has been set, false otherwise.
 */
/* static */ bool FontProviderManager::FindFallbackFont(FontCacheSettings *settings, const std::string &language_isocode, MissingGlyphSearcher *callback)
{
	return std::ranges::any_of(FontProviderManager::GetProviders(),
		[&](auto *provider) { return provider->FindFallbackFont(settings, language_isocode, callback); });
}

/**
 * Get the scalable font size to use for a FontSize.
 * @param fs FontSize to get the scalable font size for.
 * @return Scalable font size to use.
 */
uint GetFontCacheFontSize(FontSize fs)
{
	return openttd_rust_get_font_cache_font_size(fs);
}

/**
 * Get font to use for a given font size.
 * @param fs Font size.
 * @return If configured, the font name to use, or the path of the default TrueType font if sprites are not preferred.
 */
std::string GetFontCacheFontName(FontSize fs)
{
	std::string name;
	openttd_rust_get_font_cache_font_name(fs, RustStringAppend, &name);
	return name;
}

/**
 * Whether to search for a monospace font or not.
 * @return True if searching for monospace.
 */
bool MissingGlyphSearcher::Monospace()
{
	return openttd_rust_missing_glyphs_monospace(this->searcher) != 0;
}

/**
 * Set the right font names, in the settings that Rust owns.
 * @param font_name The new font name.
 * @param os_data Opaque pointer to OS-specific data.
 */
void MissingGlyphSearcher::SetFontNames(FontCacheSettings *, std::string_view font_name, const void *os_data)
{
	openttd_rust_missing_glyphs_set_font_names(this->searcher, RustByteSpan(font_name), os_data);
}

/**
 * Check whether there are glyphs missing in the current language.
 * @return If glyphs are missing, return \c true, else return \c false.
 */
bool MissingGlyphSearcher::FindMissingGlyphs()
{
	return openttd_rust_missing_glyphs_find(this->searcher) != 0;
}

/** The font that `load_font` returned as an opaque pointer. */
static TrueTypeFontCache *Font(void *font)
{
	return static_cast<TrueTypeFontCache *>(font);
}

static const OpenTTDFontServices _rust_font_services{
	.clear_font = [](void *font, FontMetrics *metrics) noexcept {
		Font(font)->ClearFontCache();
		*metrics = Font(font)->GetMetrics();
	},
	.delete_font = [](void *font) noexcept { delete Font(font); },
	.find_fallback_font = [](OpenTTDByteSpan language_isocode, const void *searcher) noexcept -> uint8_t {
		MissingGlyphSearcher callback{searcher};
		return FontProviderManager::FindFallbackFont(&_fcsettings, std::string{RustByteSpanView(language_isocode)}, &callback);
	},
	.free_glyph = [](void *data) noexcept { delete[] static_cast<std::byte *>(data); },
	.get_font_name = [](void *font, OpenTTDRustStringSink sink, void *target) noexcept {
		std::string name = Font(font)->GetFontName();
		sink(target, reinterpret_cast<const uint8_t *>(name.data()), name.size());
	},
	.get_os_handle = [](void *font) noexcept -> const void * { return Font(font)->GetOSHandle(); },
	.load_font = [](uint8_t fs, FontMetrics *metrics) noexcept -> void * {
		/* Every factory of a platform makes a TrueTypeFontCache. */
		auto *font = static_cast<TrueTypeFontCache *>(FontProviderManager::LoadFont(static_cast<FontSize>(fs), FontType::TrueType).release());
		if (font != nullptr) *metrics = font->GetMetrics();
		return font;
	},
	.map_char_to_glyph = [](void *font, uint32_t key, bool allow_fallback) noexcept -> uint32_t { return Font(font)->MapCharToGlyph(key, allow_fallback); },
	.render_glyph = [](void *font, uint32_t key, bool aa, uint8_t *width) noexcept -> void * {
		auto glyph = Font(font)->Render(key, aa);
		*width = glyph.width;
		return glyph.data.release();
	},
};
[[maybe_unused]] static const bool _rust_font_bound = (openttd_rust_fontcache_bind(&_rust_font_services), true);
#include "abi-visit-OpenTTDFontServices.hpp"
bool CheckAbi_native_fontcache() { return AbiServicesComplete(_rust_font_services); }
