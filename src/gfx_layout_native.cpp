/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file gfx_layout_native.cpp The platform's own text layout, as the table through which Rust calls it. */

#include "stdafx.h"
#include "gfx_layout.h"
#include "rust/gfx_layout_table.h"
#include "rust/service_table_check.hpp"

#ifdef WITH_UNISCRIBE
#include "os/windows/string_uniscribe.h"
#endif /* WITH_UNISCRIBE */

#ifdef WITH_COCOA
#include "os/macosx/string_osx.h"
#endif

#include <deque>

#include "safeguards.h"

#ifdef WITH_UNISCRIBE
using NativeLayoutFactory = UniscribeParagraphLayoutFactory;
#else
using NativeLayoutFactory = CoreTextParagraphLayoutFactory;
#endif /* WITH_UNISCRIBE */

static_assert(sizeof(NativeLayoutFactory::CharType) == sizeof(uint16_t) && NativeLayoutFactory::SUPPORTS_RTL);
static_assert(sizeof(ParagraphLayouter::Position) == sizeof(GlyphPosition));

/** A paragraph of the platform, with what it points to. */
struct NativeParagraph {
	std::deque<Font> fonts; ///< The fonts of the text.
	FontMap runs; ///< Where each font ends.
	std::unique_ptr<ParagraphLayouter> layout; ///< Layout of the paragraph.
};

/** The paragraph that `layout_paragraph` returned as an opaque pointer. */
static NativeParagraph *Paragraph(void *paragraph)
{
	return static_cast<NativeParagraph *>(paragraph);
}

static const OpenTTDLayoutServices _rust_layout_services{
	.free_paragraph = [](void *paragraph) noexcept { delete Paragraph(paragraph); },
	.layout_paragraph = [](uint16_t *buff, size_t length, const LayoutFontRun *fonts, size_t font_count) noexcept -> void * {
		auto paragraph = std::make_unique<NativeParagraph>();
		for (const LayoutFontRun &run : std::span{fonts, font_count}) {
			paragraph->runs.emplace_back(static_cast<int>(run.end), &paragraph->fonts.emplace_back(run.font.size, run.font.colour));
		}
		auto *begin = reinterpret_cast<NativeLayoutFactory::CharType *>(buff);
		paragraph->layout = NativeLayoutFactory::GetParagraphLayout(begin, begin + length, paragraph->runs);
		return paragraph->layout == nullptr ? nullptr : paragraph.release();
	},
	.next_line = [](void *paragraph, int32_t max_width, void *runs, int32_t *width) noexcept -> uint8_t {
		auto line = Paragraph(paragraph)->layout->NextLine(max_width);
		if (line == nullptr) return 0;
		for (int i = 0; i < line->CountRuns(); i++) {
			const ParagraphLayouter::VisualRun &run = line->GetVisualRun(i);
			const Font *font = run.GetFont();
			const size_t count = run.GetGlyphCount();
			/* Uniscribe's map reads its first entry, which a run without glyphs does not have. */
			std::span<const int> glyph_to_char = count == 0 ? std::span<const int>{} : run.GetGlyphToCharMap();
			openttd_rust_layout_add_run(runs, {font->fc->GetSize(), font->colour}, run.GetGlyphs().data(), run.GetPositions().data(), glyph_to_char.data(), count);
		}
		*width = line->GetWidth();
		return 1;
	},
	.reflow = [](void *paragraph) noexcept { Paragraph(paragraph)->layout->Reflow(); },
	.reset_script_cache = [](uint8_t size) noexcept {
#ifdef WITH_UNISCRIBE
		UniscribeResetScriptCache(static_cast<FontSize>(size));
#else
		MacOSResetScriptCache(static_cast<FontSize>(size));
#endif /* WITH_UNISCRIBE */
	},
};
[[maybe_unused]] static const bool _rust_layout_bound = (openttd_rust_layout_bind(&_rust_layout_services), true);
#include "abi-visit-OpenTTDLayoutServices.hpp"
bool CheckAbi_gfx_layout_native() { return AbiServicesComplete(_rust_layout_services); }
