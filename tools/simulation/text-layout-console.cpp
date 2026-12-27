/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file text-layout-console.cpp The lines, runs and glyphs that both games lay the same texts out as. */
/* One adapter has the commands of both files; the last function here registers them. */
#define __wrap__Z22IConsoleStdLibRegisterv RegisterFontsScenario
#include "fonts-console.cpp"
#undef __wrap__Z22IConsoleStdLibRegisterv
#include "core/utf8.hpp"
#include "gfx_layout.h"
#include "table/control_codes.h"

/** The font of a run is a pointer in one game and a value in the other. */
[[maybe_unused]] static Font FontOf(const Font *font) { return *font; }
[[maybe_unused]] static Font FontOf(const Font &font) { return font; }

/** The characters of these codes in UTF-8. */
template <typename... Codes>
static std::string Chars(Codes... codes)
{
	std::string result;
	for (char32_t c : {static_cast<char32_t>(codes)...}) {
		auto [buf, len] = EncodeUtf8(c);
		result.append(buf, len);
	}
	return result;
}

/** A text to lay out. */
struct SampleText {
	std::string_view name;
	std::string text;
	std::span<const int> widths; ///< The maximum widths, in this order.
};

static constexpr int UNLIMITED[] = {INT32_MAX};
/**
 * Several that break within a run, one narrower than a glyph, and the first again.
 * The original's ICU layout reads the text it breaks after freeing it. That does no harm to a paragraph of up to 27 UTF-16 units,
 * which has its copy on the stack, so only those have such widths. Nor may a right-to-left run that wraps have two ligatures: the
 * original would read past its glyphs.
 */
static constexpr int NARROW[] = {INT32_MAX, 90, 47, 20, 3, 90};
/** For a longer paragraph whose first word is longer than the overwritten part, and narrower than these. */
static constexpr int WIDE[] = {INT32_MAX, 330, 260};

static const std::vector<SampleText> &Texts()
{
	static const std::vector<SampleText> texts{
		{"empty", "", UNLIMITED},
		{"blank-lines", "\n\nab\n", NARROW},
		{"latin", "Office waffles fit, ab", NARROW},
		{"spaces", "a  b   ", NARROW},
		{"one-word", "Transportgesellschaft", NARROW},
		{"long", "Transportgesellschaften fahren \u00FCber viele Br\u00FCcken und durch Tunnel (1950)", WIDE},
		{"hebrew", "\u05E9\u05DC\u05D5\u05DD \u05E8\u05DB\u05D1\u05EA \u05EA\u05D7\u05E0\u05D4", NARROW},
		{"hebrew-mixed", "Train (\u05E8\u05DB\u05D1\u05EA 12) goes", NARROW},
		{"arabic", "\u0642\u0637\u0627\u0631 \u0645\u062D\u0637\u0629 \u0645\u062F\u064A\u0646\u0629", NARROW},
		{"arabic-joined", "\u0633\u0645\u0633\u0645", UNLIMITED},
		{"arabic-ligature", "\u0633\u0644\u0627\u0645 \u0645\u062D\u0637\u0629", NARROW},
		{"arabic-marks", "\u0645\u064F\u062F\u064E\u0631\u0651\u0650\u0633\u064E\u0629", UNLIMITED},
		{"arabic-mixed", "Bus [\u0645\u062D\u0637\u0629 45] 7", NARROW},
		{"thai", "\u0E2A\u0E16\u0E32\u0E19\u0E35\u0E23\u0E16\u0E44\u0E1F \u0E19\u0E49\u0E33", NARROW},
		{"thai-mixed", "Boat (\u0E19\u0E49\u0E33) 3 \u0E40\u0E23\u0E37\u0E2D", NARROW},
		/* The text of ICU's srtest.cpp: eight scripts, the last one outside the first plane. */
		{"scripts", " \u0946\u0939\u093F\u0928\u094D\u0926\u0940 \u0627\u0644\u0639\u0631\u0628\u064A\u0629 \u0420\u0443\u0441\u0441\u043A\u0438\u0439 English "
			"\u6F22\u5B75\u3068\u3072\u3089\u304C\u306A\u3068\u30AB\u30BF\u30AB\u30CA\U00010400\U00010401\U00010402\U00010403", UNLIMITED},
		{"outside-first-plane", "A\U0001F682 b \U00010400\U00010401 c", NARROW},
		{"colours", Chars(SCC_RED) + "red " + Chars(SCC_PUSH_COLOUR, SCC_BLUE) + "blue " + Chars(SCC_POP_COLOUR) + "red" + Chars(SCC_POP_COLOUR, SCC_YELLOW) + "\nyellow", NARROW},
		{"sizes", "ab" + Chars(SCC_TINYFONT) + "small " + Chars(SCC_BIGFONT) + "big" + Chars(SCC_MONOFONT) + " mono" + Chars(SCC_NORMALFONT) + " x\ny", NARROW},
		{"sprites", "x" + Chars(SCC_TRAIN) + "y " + Chars(SCC_UP_ARROW) + " \u05E9" + Chars(SCC_TRAIN) + "\u05DC", NARROW},
		{"direction-marks", "a\u200Eb \u200F\u05E9\u05DC\u202B c\u202C d", NARROW},
		{"malformed", "a\x80\xC3 b\xE2\x82 c", NARROW},
		{"surrogates", "a\xED\xA0\x80" "b \xED\xB0\x80" "c", NARROW},
	};
	return texts;
}

/** The lines of a text, and in each of its runs the glyphs with their positions and characters. */
static void PrintLayout(std::string_view name, std::string_view text, int width, FontSize fs)
{
	Layouter layout(text, width, fs);
	const Dimension bounds = layout.GetBounds();
	fmt::print(stderr, "LAYOUT text {} from {} within {}: {} lines {}x{}\n", name, FontSizeToName(fs), width, layout.size(), bounds.width, bounds.height);
	for (const auto *line : layout) {
		fmt::print(stderr, "LAYOUT line width {} leading {} runs {}\n", line->GetWidth(), line->GetLeading(), line->CountRuns());
		for (int i = 0; i < line->CountRuns(); i++) {
			const auto &run = line->GetVisualRun(i);
			const Font font = FontOf(run.GetFont());
			std::string glyphs;
			for (int j = 0; j < run.GetGlyphCount(); j++) {
				const auto &position = run.GetPositions()[j];
				format_append(glyphs, " {}:{}@{},{},{}", run.GetGlyphToCharMap()[j], run.GetGlyphs()[j], position.left, position.right, position.top);
			}
			fmt::print(stderr, "LAYOUT run {} colour {:X}{}\n", FontSizeToName(font.fc->GetSize()), to_underlying(font.colour), glyphs);
		}
	}
	/* The character that a click on each line finds, with a position before the line and a line after the last one. */
	if (layout.size() < 2) return;
	std::string clicks;
	for (size_t line = 0; line <= layout.size(); line++) {
		for (int x = -1; x <= static_cast<int>(bounds.width) + 4; x += 5) format_append(clicks, " {}", layout.GetCharAtPosition(x, line));
	}
	fmt::print(stderr, "LAYOUT clicks{}\n", clicks);
}

/** Where each byte of a text of one line is, and which character is at each position. */
static void PrintCharacters(std::string_view name, std::string_view text, FontSize fs)
{
	std::string line;
	for (size_t pos = 0; pos <= text.size(); pos++) {
		const auto position = GetCharPosInString(text, pos, fs);
		format_append(line, " {},{},{}", position.left, position.right, position.top);
	}
	line += " at";
	const int width = Layouter(text, INT32_MAX, fs).GetBounds().width;
	for (int x = -1; x <= width + 1; x++) format_append(line, " {}", GetCharAtPosition(text, x, fs));
	fmt::print(stderr, "LAYOUT characters {} from {}{}\n", name, FontSizeToName(fs), line);
}

/** All texts, starting in the default font and in the one that the `font` command chose. */
static void PrintTexts()
{
	for (FontSize fs : {FS_NORMAL, FS_MONO}) {
		for (const SampleText &text : Texts()) {
			for (int width : text.widths) PrintLayout(text.name, text.text, width, fs);
			PrintCharacters(text.name, std::string_view{text.text}.substr(0, text.text.find('\n')), fs);
		}
	}
}

/** Read a language pack and nothing more: the fonts stay, and so does what the layouts keep. */
static void ReadLanguage(std::string_view isocode)
{
	for (const LanguageMetadata &lang : _languages) {
		if (isocode == Header(lang).isocode && ReadLanguagePack(&lang)) return;
	}
	std::abort();
}

/** What the layouts keep of a text when something else changes. */
static void Cache()
{
	const std::string text = "Train (\u05E8\u05DB\u05D1\u05EA 9)";
	auto print = [&text](std::string_view when) {
		for (int width : {INT32_MAX, 60, INT32_MAX}) PrintLayout(when, text, width, FS_NORMAL);
	};
	print("cache-before");
	ReadLanguage("he_IL");
	print("cache-other-language");
	FontCache::ClearFontCaches(FONTSIZES_ALL);
	print("cache-cleared");
	ReadLanguage("en_GB");
	SetAntiAliasing(false);
	print("cache-without-anti-aliasing");
	SetScale(200);
	print("cache-scaled");
	SetAntiAliasing(true);
	SetScale(100);
	print("cache-after");
}

/** A line that is wider than a position can tell, about 40000 to 60000 pixels, with a second run after that. */
static void Long()
{
	SetScale(500);
	const std::string text = std::string(1100, 'W') + Chars(SCC_RED) + "end";
	PrintLayout("overlong", text, INT32_MAX, FS_NORMAL);
	for (size_t pos : {size_t{0}, size_t{900}, size_t{1099}, text.size() - 1, text.size()}) {
		const auto position = GetCharPosInString(text, pos);
		fmt::print(stderr, "LAYOUT overlong character {} {},{},{}\n", pos, position.left, position.right, position.top);
	}
	for (int x : {0, 100, 32000, 32767, 32768, 40000}) fmt::print(stderr, "LAYOUT overlong at {} {}\n", x, GetCharAtPosition(text, x));
	SetScale(100);
}

/** A text that is first laid out in no width at all. A second time, both games would never end it. */
static void NoWidth()
{
	FontCache::ClearFontCaches(FONTSIZES_ALL);
	PrintLayout("no-width", "seen here first", 0, FS_NORMAL);
}

static bool TextLayoutScenario(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	const std::string_view part = args[1];
	const std::string_view name = args.size() > 2 ? args[2] : std::string_view{};
	fmt::print(stderr, "LAYOUT part {} {}\n", part, name);
	if (part == "begin") {
		Begin();
	} else if (part == "sprites") {
		SetPreferSprite(name == "on");
	} else if (part == "language") {
		ReadLanguage(name);
		FontCache::ClearFontCaches(FONTSIZES_ALL);
	} else if (part == "texts") {
		PrintTexts();
	} else if (part == "cache") {
		Cache();
	} else if (part == "long") {
		Long();
	} else if (part == "no-width") {
		NoWidth();
	} else if (part == "end") {
		SelectBlitter("null");
		SetScale(-1);
		fmt::print(stderr, "LAYOUT complete\n");
	} else {
		return false;
	}
	return true;
}

extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	RegisterFontsScenario();
	IConsole::CmdRegister("text_layout_scenario", TextLayoutScenario);
}
