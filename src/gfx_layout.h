/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file gfx_layout.h Functions related to laying out the texts. */

#ifndef GFX_LAYOUT_H
#define GFX_LAYOUT_H

#include "fontcache.h"
#include "rust/gfx_layout_ffi.h"
#include "rust/string_services.h"

#include <span>
#include <string_view>

/**
 * Container with information about a font.
 */
class Font {
public:
	FontCache *fc;     ///< The font we are using.
	TextColour colour; ///< The colour this font has to be.

	/**
	 * Construct a new font.
	 * @param size   The font size to use for this font.
	 * @param colour The colour to draw this font in.
	 */
	Font(FontSize size, TextColour colour) : fc(FontCache::Get(size)), colour(colour) {}
};

#if defined(WITH_UNISCRIBE) || defined(WITH_COCOA)
/** Mapping from index to font. The pointer is owned by the paragraph of gfx_layout_native.cpp. */
using FontMap = std::vector<std::pair<int, Font *>>;

/**
 * Interface of the layouts of the platforms that have one of their own.
 */
class ParagraphLayouter {
public:
	virtual ~ParagraphLayouter() = default;

	/** Position of a glyph within a VisualRun. */
	class Position : public GlyphPosition {
	public:
		constexpr inline Position(int16_t left, int16_t right, int16_t top) : GlyphPosition{left, right, top} { }
	};

	/** Visual run contains data about the bit of text with the same font. */
	class VisualRun {
	public:
		virtual ~VisualRun() = default;
		virtual const Font *GetFont() const = 0;
		virtual int GetGlyphCount() const = 0;
		virtual std::span<const GlyphID> GetGlyphs() const = 0;
		virtual std::span<const Position> GetPositions() const = 0;
		virtual int GetLeading() const = 0;
		virtual std::span<const int> GetGlyphToCharMap() const = 0;
	};

	/** A single line worth of VisualRuns. */
	class Line {
	public:
		virtual ~Line() = default;
		virtual int GetLeading() const = 0;
		virtual int GetWidth() const = 0;
		virtual int CountRuns() const = 0;
		virtual const VisualRun &GetVisualRun(int run) const = 0;
		virtual int GetInternalCharLength(char32_t c) const = 0;
	};

	virtual void Reflow() = 0;
	virtual std::unique_ptr<const Line> NextLine(int max_width) = 0;
};
#endif /* WITH_UNISCRIBE || WITH_COCOA */

/** Visual run contains data about the bit of text with the same font. Rust owns it (`gfx_layout.rs`). */
class LayoutRun : LayoutRunRecord {
public:
	Font GetFont() const { return Font(this->font.size, this->font.colour); }
	int GetGlyphCount() const { return static_cast<int>(this->glyphs.size()); }
	std::span<const GlyphID> GetGlyphs() const { return this->glyphs; }
	std::span<const GlyphPosition> GetPositions() const { return this->positions; }
	std::span<const int> GetGlyphToCharMap() const { return this->glyph_to_char; }
};
static_assert(sizeof(LayoutRun) == sizeof(LayoutRunRecord));

/** A single line worth of visual runs. Rust owns it (`gfx_layout.rs`). */
class LayoutLine : LayoutLineRecord {
public:
	int GetLeading() const { return this->leading; }
	int GetWidth() const { return this->width; }
	int CountRuns() const { return static_cast<int>(this->runs.size()); }
	const LayoutRun &GetVisualRun(int run) const { return this->runs[run]; }
};
static_assert(sizeof(LayoutLine) == sizeof(LayoutLineRecord));

/**
 * The layouter performs all the layout work.
 *
 * It holds a share of each line of the text; Rust makes and caches them.
 */
class Layouter {
	std::string_view string; ///< Pointer to the original string.
	LayoutLines lines; ///< The lines, which the constructor makes and the destructor gives back.

public:
	/**
	 * Create a new layouter.
	 * @param str      The string to create the layout for.
	 * @param maxw     The maximum width.
	 * @param fontsize The size of font to use.
	 */
	Layouter(std::string_view str, int maxw = INT32_MAX, FontSize fontsize = FS_NORMAL) : string(str)
	{
		openttd_rust_layouter_new(&this->lines, RustByteSpan(str), maxw, fontsize);
	}

	~Layouter() { openttd_rust_layouter_free(&this->lines); }

	Layouter(const Layouter &) = delete;
	Layouter &operator=(const Layouter &) = delete;

	size_t size() const { return this->lines.size(); }
	bool empty() const { return this->lines.empty(); }
	const LayoutLine *front() const { return this->lines.front(); }
	const LayoutLine * const *begin() const { return this->lines.begin(); }
	const LayoutLine * const *end() const { return this->lines.end(); }

	/**
	 * Get the boundaries of this paragraph.
	 * @return The boundaries.
	 */
	Dimension GetBounds() const
	{
		Dimension d;
		openttd_rust_layouter_get_bounds(&this->lines, &d.width, &d.height);
		return d;
	}

	/**
	 * Get the character that is at a pixel position in the first line of the layouted text.
	 * @param x Position in the string.
	 * @param line_index Which line of the layout to search
	 * @return String offset of the position (bytes) or -1 if no character is at the position.
	 */
	ptrdiff_t GetCharAtPosition(int x, size_t line_index) const
	{
		return openttd_rust_layouter_get_char_at_position(&this->lines, RustByteSpan(this->string), x, line_index);
	}
};

/**
 * Get the leading corner of a character in a single-line string relative
 * to the start of the string.
 * @param str String containing the character.
 * @param pos Index to the character in the string.
 * @param start_fontsize Font size to start the text with.
 * @return Upper left corner of the glyph associated with the character.
 */
inline GlyphPosition GetCharPosInString(std::string_view str, size_t pos, FontSize start_fontsize = FS_NORMAL)
{
	return openttd_rust_get_char_pos_in_string(RustByteSpan(str), pos, start_fontsize);
}

/**
 * Get the character from a string that is drawn at a specific position.
 * @param str String to test.
 * @param x Position relative to the start of the string.
 * @param start_fontsize Font size to start the text with.
 * @return Index of the character position or -1 if there is no character at the position.
 */
inline ptrdiff_t GetCharAtPosition(std::string_view str, int x, FontSize start_fontsize = FS_NORMAL)
{
	return openttd_rust_get_char_at_position(RustByteSpan(str), x, start_fontsize);
}

#endif /* GFX_LAYOUT_H */
