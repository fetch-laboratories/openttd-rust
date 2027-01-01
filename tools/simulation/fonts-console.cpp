/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fonts-console.cpp What both games measure, render and look up in the same fonts, and which fallback fonts they find. */
#include "stdafx.h"
#include "console_internal.h"
#ifdef WITH_RUST
#include "blitter/base.hpp"
#else
#include "blitter/factory.hpp"
#endif
#include "core/format.hpp"
#include "fontcache.h"
#include "gfx_func.h"
#include "language.h"
#include "spritecache.h"
#include "string_func.h"
#include "strings_func.h"
#include "zoom_type.h"

#ifdef WITH_RUST
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang.header; }

static void SearchLines(std::span<const std::string_view> lines)
{
	const OpenTTDTextLines text{
		.context = lines.data(),
		.count = lines.size(),
		.line = [](const void *context, size_t index, size_t *size) noexcept {
			std::string_view line = static_cast<const std::string_view *>(context)[index];
			*size = line.size();
			return reinterpret_cast<const uint8_t *>(line.data());
		},
	};
	CheckForMissingGlyphs(&text);
}
#else
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang; }

/** Searches lines as the window of a text file does. */
struct LineSearcher : MissingGlyphSearcher {
	std::span<const std::string_view> lines;
	size_t next = 0;

	LineSearcher(std::span<const std::string_view> lines) : lines(lines) {}

	void Reset() override { this->next = 0; }
	FontSize DefaultSize() override { return FS_MONO; }
	bool Monospace() override { return true; }

	std::optional<std::string_view> NextString() override
	{
		if (this->next >= this->lines.size()) return std::nullopt;
		return this->lines[this->next++];
	}

	void SetFontNames(FontCacheSettings *settings, std::string_view font_name, const void *os_data) override
	{
		settings->mono.font = font_name;
		settings->mono.os_handle = os_data;
	}
};

static void SearchLines(std::span<const std::string_view> lines)
{
	LineSearcher searcher(lines);
	CheckForMissingGlyphs(&searcher);
}
#endif

/** The first and the last character of a range, and the step within it. */
struct Range {
	char32_t first;
	char32_t last;
	char32_t step = 1;
};

/** Latin, combining marks, Greek, Cyrillic and Hebrew, the moved characters of table/unicode.h, the sprite range, and some that no font has. */
static constexpr Range EVERY[] = {
	{0x20, 0x7E}, {0xA0, 0xFF}, {0x10D, 0x10D}, {0x178, 0x178}, {0x300, 0x30F}, {0x391, 0x3C9}, {0x410, 0x44F}, {0x5D0, 0x5EA},
	{0x627, 0x627}, {0x200E, 0x200F}, {0x2026, 0x2026}, {0x4E2D, 0x4E2D}, {0xE200, 0xE2FF, 5}, {0xE2FF, 0xE300}, {0xF8FF, 0xF8FF}, {0x1F682, 0x1F682},
};
/** What shows which font it is; the bitmap fonts have some of these. */
static constexpr Range FEW[] = {{'?', 'C'}, {'g', 'g'}, {0xE9, 0xE9}, {0x5D0, 0x5D0}, {0x627, 0x627}, {0xE2A0, 0xE2A0}, {0xF8FF, 0xF8FF}};

/** FNV-1a over the header and the pixels of a sprite of a simple blitter. */
#ifdef WITH_RUST
static uint8_t CurrentBlitterDepth() { return Blitter(openttd_rust_blitter_current()).GetScreenDepth(); }
#else
static uint8_t CurrentBlitterDepth() { return BlitterFactory::GetCurrentBlitter()->GetScreenDepth(); }
#endif

static uint64_t Digest(const Sprite *sprite)
{
	uint64_t value = 0xCBF29CE484222325;
	auto add = [&value](uint8_t byte) { value = (value ^ byte) * 0x100000001B3; };
	for (int number : {int{sprite->width}, int{sprite->height}, int{sprite->x_offs}, int{sprite->y_offs}}) {
		add(GB(number, 0, 8));
		add(GB(number, 8, 8));
	}
	/* 32bpp-simple stores six bytes for a pixel, 8bpp-simple one. */
	const size_t pixel_size = CurrentBlitterDepth() == 32 ? 6 : 1;
	const uint8_t *data = reinterpret_cast<const uint8_t *>(sprite) + sizeof(Sprite);
	for (size_t i = 0; i < pixel_size * sprite->width * sprite->height; i++) add(data[i]);
	return value;
}

/** The fonts of all sizes, and in each of them the glyph of a character with and without the sprite font, its width and its sprite. */
static void Print(std::string_view name, std::span<const Range> ranges)
{
	for (FontSize fs : FONTSIZES_ALL) {
		FontCache *fc = FontCache::Get(fs);
		fmt::print(stderr, "FONTS {} size {} \"{}\" {} {} {} {} shadow {} parent {}\n", name, FontSizeToName(fs), fc->GetFontName(),
			fc->GetFontSize(), fc->GetHeight(), fc->GetAscender(), fc->GetDescender(), fc->GetDrawGlyphShadow(), fc->HasParent());
	}
	for (const Range &range : ranges) {
		for (char32_t c = range.first; c <= range.last; c += range.step) {
			std::string line;
			for (FontSize fs : FONTSIZES_ALL) {
				FontCache *fc = FontCache::Get(fs);
				const GlyphID glyph = fc->MapCharToGlyph(c);
				/* The width first for one half of the characters, as either call makes the glyph. */
				const uint width = c % 2 == 0 ? fc->GetGlyphWidth(glyph) : 0;
				const uint64_t digest = Digest(fc->GetGlyph(glyph));
				format_append(line, " | {} {} {} {} {:016x}", glyph, fc->MapCharToGlyph(c, false), width, fc->GetGlyphWidth(glyph), digest);
			}
			fmt::print(stderr, "FONTS {} char {:X}{}\n", name, static_cast<uint32_t>(c), line);
		}
	}
}

/** The caches hold sprites of the blitter before. */
static void SelectBlitter(std::string_view name)
{
#ifdef WITH_RUST
	if (openttd_rust_blitter_select({reinterpret_cast<const uint8_t *>(name.data()), name.size()}) == OpenTTDBlitterKind::Invalid) std::abort();
#else
	if (BlitterFactory::SelectBlitter(name) == nullptr) std::abort();
#endif
	GfxClearSpriteCache();
	FontCache::ClearFontCaches(FONTSIZES_ALL);
}

static void SetScale(int scale)
{
	_gui_scale_cfg = scale;
	AdjustGUIZoom(false);
}

static void SetPreferSprite(bool prefer_sprite)
{
	_fcsettings.prefer_sprite = prefer_sprite;
	FontCache::LoadFontCaches(FONTSIZES_ALL);
}

static void SetAntiAliasing(bool global_aa)
{
	_fcsettings.global_aa = global_aa;
	FontCache::ClearFontCaches(FONTSIZES_ALL);
}

/** Choose a blitter that makes glyphs. The null driver has no screen that this blitter could draw to; the script with #End runs in one step of the game loop, so nothing is drawn before then. */
static void Begin()
{
	SelectBlitter("32bpp-simple");
	SetScale(100);
}

static void End()
{
	SelectBlitter("null");
	SetScale(-1);
	fmt::print(stderr, "FONTS complete\n");
}

/** The sprite fonts and the default fonts at several interface scales. */
static void Fonts()
{
	for (bool prefer_sprite : {true, false}) {
		SetPreferSprite(prefer_sprite);
		for (std::string_view blitter : {"8bpp-simple", "32bpp-simple"}) {
			SelectBlitter(blitter);
			for (bool global_aa : {false, true}) {
				SetAntiAliasing(global_aa);
				/* Without 32 bits per pixel the setting has no effect, which one scale shows. */
				const bool is_brief = global_aa && (prefer_sprite || CurrentBlitterDepth() != 32);
				for (int scale : {100, 125, 200, 300, 500}) {
					if (is_brief && scale != 125) continue;
					SetScale(scale);
					Print(fmt::format("{} {} aa-{} {}", prefer_sprite ? "sprite" : "default", blitter, global_aa, scale), EVERY);
				}
			}
		}
		SetScale(100);
	}
}

/** The sprite font below another keeps the measures of the scale it was last cleared at. */
static void Clearing()
{
	SetPreferSprite(true);
	SetScale(200);
	SetPreferSprite(false);
	Print("clearing loaded", FEW);
	SetScale(300);
	Print("clearing scaled", FEW);
	SetPreferSprite(true);
	Print("clearing unloaded", FEW);
	FontCache::ClearFontCaches(FONTSIZES_REQUIRED);
	Print("clearing cleared", FEW);
	SetPreferSprite(false);
	SetScale(100);
	FontCache::ClearFontCaches(FONTSIZES_ALL);
}

/** The width table, with characters after its end, and the numbers that measure a column. */
static void Widths(std::string_view name)
{
	for (int scale : {100, 300}) {
		SetScale(scale);
		LoadStringWidthTable(FONTSIZES_ALL);
		for (FontSize fs : FONTSIZES_ALL) {
			std::string line;
			for (char32_t c = 0x20; c < 0x120; c++) format_append(line, " {}", GetCharacterWidth(fs, c));
			format_append(line, " digit {} digits", GetDigitWidth(fs));
			for (uint count : {0, 1, 2, 3, 10, 19, 20, 21}) format_append(line, " {}", GetParamMaxDigits(count, fs));
			line += " values";
			for (uint64_t value : {uint64_t{0}, uint64_t{9}, uint64_t{10}, uint64_t{12345}, UINT64_MAX}) format_append(line, " {} {}", GetParamMaxValue(value, 0, fs), GetParamMaxValue(value, 4, fs));
			fmt::print(stderr, "FONTS widths {} {} {}{}\n", name, scale, FontSizeToName(fs), line);
		}
	}
	SetScale(100);
}

/** Read a language pack, and search the fonts for its characters. */
static bool Language(std::string_view isocode)
{
	for (const LanguageMetadata &lang : _languages) {
		if (isocode != Header(lang).isocode) continue;
		if (!ReadLanguagePack(&lang)) return false;
		CheckForMissingGlyphs();
		return true;
	}
	return false;
}

/** Search the mono font for the characters of a text file. */
static void Text(std::string_view name)
{
	std::vector<std::string_view> lines{"", "plain text", "\xE2\x80\x8E\xEE\x8A\xA0 marks that no font needs"};
	if (name == "hebrew") lines.push_back("\xD7\xA9\xD7\x9C\xD7\x95\xD7\x9D");
	if (name == "arabic") lines.push_back("\xD8\xB3\xD9\x84\xD8\xA7\xD9\x85");
	/* A code in the text chooses another font, which has the letter after it. */
	if (name == "code") lines.push_back("\xEE\x80\x84\xD7\xA9");
	SearchLines(lines);
}

static bool FontsScenario(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	const std::string_view part = args[1];
	const std::string_view name = args.size() > 2 ? args[2] : std::string_view{};
	fmt::print(stderr, "FONTS part {} {}\n", part, name);
	if (part == "begin") {
		Begin();
	} else if (part == "fonts") {
		Fonts();
	} else if (part == "clearing") {
		Clearing();
	} else if (part == "widths") {
		Widths(name);
	} else if (part == "aa") {
		SetAntiAliasing(name == "on");
	} else if (part == "language") {
		if (!Language(name)) std::abort();
	} else if (part == "text") {
		Text(name);
	} else if (part == "print") {
		Print(name, FEW);
	} else if (part == "end") {
		End();
	} else {
		return false;
	}
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("fonts_scenario", FontsScenario);
}
