/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file strings-console.cpp Language packs, collation, text search, the text cursor, string filters and currencies. */
#include "stdafx.h"
#include "console_internal.h"
#include "core/format.hpp"
#include "currency.h"
#include "language.h"
#include "news_gui.h"
#include "settings_type.h"
#include "string_base.h"
#include "string_func.h"
#include "stringfilter_type.h"
#include "strings_func.h"
#include "timer/timer.h"
#include "timer/timer_game_calendar.h"
#include "clock-fixture.hpp"
#include "table/strings.h"

#ifdef WITH_RUST
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang.header; }
static std::string_view Text(const RustVector<uint8_t> &text) { return RustBytesView(text); }
static void Assign(RustVector<uint8_t> &text, std::string_view value) { RustBytesAssign(text, value); }
#else
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang; }
static std::string_view Text(const std::string &text) { return text; }
static void Assign(std::string &text, std::string_view value) { text = value; }
#endif

static std::string Hex(std::string_view text)
{
	std::string out = text.empty() ? "-" : "";
	for (unsigned char c : text) out += fmt::format("{:02x}", c);
	return out;
}

/** FNV-1a, with each text's length in front of it. */
static void Hash(uint64_t &hash, std::string_view text)
{
	auto add = [&hash](uint8_t byte) { hash = (hash ^ byte) * 0x100000001B3; };
	for (size_t size = text.size(), i = 0; i < 4; i++, size >>= 8) add(static_cast<uint8_t>(size));
	for (unsigned char c : text) add(c);
}

using namespace std::literals;
/** Names with numbers, accents, garbage in front, several scripts, malformed text and characters a collator ignores. */
static const std::string_view NAMES[] = {
	""sv, " "sv, "a"sv, "A"sv, "b"sv, "B"sv, "ab"sv, "Train 2"sv, "Train 10"sv, "train 010"sv, "Train 2 b"sv, "~ Train 3"sv,
	"(1) x"sv, "\xEE\x80\x95" "Coloured"sv, "e"sv, "\xC3\xA9"sv, "e\xCC\x81"sv, "\xC3\x89t\xC3\xA9 2"sv, "z"sv, "\xC3\xA4"sv, "\xC3\xB6l"sv, "oel"sv,
	"\xC3\x9F"sv, "ss"sv, "I"sv, "i"sv, "\xC4\xB0"sv, "\xC4\xB1"sv, "chata"sv, "cukr"sv, "\xC4\x8D" "aj"sv,
	"\xE4\xB8\xAD\xE6\x96\x87\xE7\xAB\x99\xE3\x80\x80\xE5\x8C\x97"sv, "\xE6\x9D\xB1\xE4\xBA\xAC \xE9\xA7\x85"sv, "\xED\x95\x9C\xEA\xB5\xAD"sv, "\xD0\x96\xD1\x91\xD0\xBB\xD1\x82 5"sv,
	"\xD7\xA9\xD7\x9C\xD7\x95\xD7\x9D"sv, "\xE0\xB8\x81\xE0\xB8\xB3\xE0\xB9\x81\xE0\xB8\x9E\xE0\xB8\x87"sv, "x\xF0\x9F\x9A\x82\xF0\x9F\x91\xA8\xE2\x80\x8D\xF0\x9F\x91\xA9 y"sv,
	"bad\xFF\x80 end\xC3"sv, "\xED\xA0\x80q"sv, "\xC2\xAD"sv, "\xE2\x80\x8B"sv, "nul\0 in"sv, "two  spaces, and-more"sv,
};

static char Sign(int order)
{
	return order < 0 ? '<' : order > 0 ? '>' : '=';
}

/** The order of every pair of names, and whether the row's name contains the column's. */
static void Collation(std::string_view iso)
{
	for (size_t i = 0; i < std::size(NAMES); i++) {
		std::string order, garbage, contains, ignore_case;
		for (std::string_view name : NAMES) {
			order += Sign(StrNaturalCompare(NAMES[i], name));
			garbage += Sign(StrNaturalCompare(NAMES[i], name, true));
			contains += StrNaturalContains(NAMES[i], name) ? '1' : '0';
			ignore_case += StrNaturalContainsIgnoreCase(NAMES[i], name) ? '1' : '0';
		}
		fmt::print(stderr, "STRINGS order {} {} {} {} {} {}\n", iso, i, order, garbage, contains, ignore_case);
	}
}

/** Where a cursor stops in each name: to the end and back by each unit, and one step each way from every byte. */
static void Cursor(std::string_view iso)
{
	auto cursor = StringIterator::Create();
	fmt::print(stderr, "STRINGS cursor {} before-text {}\n", iso, cursor->SetCurPosition(0));
	for (size_t i = 0; i < std::size(NAMES); i++) {
		std::string stops;
		cursor->SetString(NAMES[i]);
		for (auto unit : {StringIterator::ITER_CHARACTER, StringIterator::ITER_WORD}) {
			/* A step that does not move, such as one back over leading white space, would repeat for ever. */
			for (size_t pos, last = StringIterator::END; (pos = cursor->Next(unit)) != StringIterator::END && pos != last; last = pos) stops += fmt::format(" {}", pos);
			stops += " |";
			for (size_t pos, last = StringIterator::END; (pos = cursor->Prev(unit)) != StringIterator::END && pos != last; last = pos) stops += fmt::format(" {}", pos);
			stops += " |";
		}
		for (size_t pos = 0; pos <= NAMES[i].size(); pos++) {
			stops += fmt::format(" {}", cursor->SetCurPosition(pos));
			for (auto unit : {StringIterator::ITER_CHARACTER, StringIterator::ITER_WORD}) {
				cursor->SetCurPosition(pos);
				stops += fmt::format(",{}", static_cast<int64_t>(cursor->Next(unit)));
				cursor->SetCurPosition(pos);
				stops += fmt::format(",{}", static_cast<int64_t>(cursor->Prev(unit)));
			}
		}
		fmt::print(stderr, "STRINGS cursor {} {}{}\n", iso, i, stops);
	}
}

/** Whether each filter term finds each name, and a name after two lines that hold a word each. */
static void Filters(std::string_view iso)
{
	static const std::string_view TERMS[] = {""sv, "  "sv, "train 2"sv, "'train 2'"sv, "\"Train 1\"0"sv, "two \"  sp\"aces"sv, "it's \"a\""sv, "''"sv, "\xC3\x89T"sv, "I"sv, "\xE3\x80\x80\xE5\x8C\x97"sv, "\xFF"sv, "TRAIN b"sv};
	for (bool sensitive : {false, true}) {
		for (bool locale_aware : {false, true}) {
			StringFilter filter;
			filter = StringFilter(&sensitive, locale_aware);
			for (std::string_view term : TERMS) {
				filter.SetFilterTerm(term);
				std::string found;
				for (std::string_view name : NAMES) {
					filter.ResetState();
					filter.AddLine(name);
					found += filter.GetState() ? '1' : '0';
				}
				filter.ResetState();
				filter.AddLine("Train"sv);
				found += filter.GetState() ? '1' : '0';
				filter.AddLine("2 b"sv);
				found += filter.GetState() ? '1' : '0';
				fmt::print(stderr, "STRINGS filter {} {} {} {} {} {}\n", iso, sensitive, locale_aware, Hex(term), filter.IsEmpty(), found);
			}
		}
	}
}

/** Read every listed pack, in the order of their ISO codes: each game's directory has its own. */
static void Languages()
{
	std::vector<const LanguageMetadata *> languages;
	for (const LanguageMetadata &lang : _languages) languages.push_back(&lang);
	std::ranges::sort(languages, {}, [](const LanguageMetadata *lang) { return std::string_view{Header(*lang).isocode}; });
	const LanguageMetadata *start = _current_language;
	for (const LanguageMetadata *lang : languages) {
		const LanguagePackHeader &header = Header(*lang);
		const std::string_view iso = header.isocode;
		fmt::print(stderr, "STRINGS language {} {} {} {} {} {} {} {} {} {:04x} {} {} {} {}\n", iso, Hex(header.name), Hex(header.own_name), Hex(header.digit_group_separator),
			Hex(header.digit_group_separator_currency), Hex(header.digit_decimal_separator), header.missing, header.plural_form, header.text_dir, header.winlangid, header.newgrflangid,
			header.num_genders, header.num_cases, header.IsReasonablyFinished());
		for (const auto &gender : header.genders) if (*gender != '\0') fmt::print(stderr, "STRINGS gender {} {}\n", iso, Hex(gender));
		for (const auto &grammar_case : header.cases) if (*grammar_case != '\0') fmt::print(stderr, "STRINGS case {} {}\n", iso, Hex(grammar_case));
		if (GetLanguage(header.newgrflangid) != lang) fmt::print(stderr, "STRINGS shadowed {}\n", iso);
		if (!ReadLanguagePack(lang)) {
			fmt::print(stderr, "STRINGS refused {} {}\n", iso, _current_language != lang);
			continue;
		}
		fmt::print(stderr, "STRINGS read {} {} {} {} {}\n", iso, GetCurrentLanguageIsoCode(), static_cast<int>(_current_text_dir), Hex(GetListSeparator()), Hex(GetEllipsis()));
		for (uint tab = 0; tab < TEXT_TAB_END; tab++) {
			if (header.offsets[tab] == 0) continue;
			uint64_t hash = 0xCBF29CE484222325;
			for (uint i = 0; i < header.offsets[tab]; i++) Hash(hash, GetStringPtr(MakeStringID(static_cast<StringTab>(tab), StringIndexInTab{i})));
			fmt::print(stderr, "STRINGS tab {} {} {} {:016x}\n", iso, tab, header.offsets[tab], hash);
		}
		Collation(iso);
		Cursor(iso);
		Filters(iso);
	}
	fmt::print(stderr, "STRINGS unknown-language {}\n", GetLanguage(0x7E) == nullptr);
	if (!ReadLanguagePack(start)) std::abort();
}

static void Currencies(std::string_view when)
{
	for (size_t i = 0; i < _currency_specs.size(); i++) {
		const CurrencySpec &c = _currency_specs[i];
		fmt::print(stderr, "STRINGS currency {} {} {} {} {} {} {} {} {} {}\n", when, i, c.rate, Hex(Text(c.separator)), c.to_euro, Hex(Text(c.prefix)), Hex(Text(c.suffix)), Hex(Text(c.code)), c.symbol_pos, c.name);
	}
}

/** What the player may choose in some years, the two resets, and the switch to the Euro at a year's end. */
static void CurrencyChanges()
{
	using C = TimerGameCalendar;
	Currencies("start");
	for (CurrencySpec &c : _currency_specs) {
		c.rate = 7;
		c.to_euro = C::Year{2033};
		c.symbol_pos = 2;
		c.name = STR_NULL;
		Assign(c.separator, "'");
		Assign(c.prefix, "a longer prefix than a short string holds");
		Assign(c.suffix, "");
		Assign(c.code, "XXX");
	}
	ResetCurrencies();
	Currencies("reset");
	ResetCurrencies(false);
	Currencies("reset-custom");
	for (int year : {1999, 2000, 2001, 2002, 2006, 2007, 2015}) {
		C::SetDate(C::ConvertYMDToDate(C::Year{year}, 0, 1), 0);
		fmt::print(stderr, "STRINGS allowed {} {:012x}\n", year, GetMaskOfAllowedCurrencies());
	}
	for (int year : {2000, 2001}) {
		for (uint8_t currency : {CURRENCY_DEM, CURRENCY_CHF, CURRENCY_EUR}) {
			_settings_game.locale.currency = currency;
			/* The day's other timers may announce a vehicle too. */
			auto economy_news = [] { return std::ranges::count(GetNews(), NewsType::Economy, &NewsItem::type); };
			const auto news = economy_news();
			C::SetDate(C::ConvertYMDToDate(C::Year{year}, 11, 31), Ticks::DAY_TICKS - 1);
			FixtureClockElapsed<C>();
			const bool added = economy_news() != news;
			fmt::print(stderr, "STRINGS new-year {} {} {} {}\n", C::year, currency, _settings_game.locale.currency, added);
			if (!added) continue;
			auto item = std::ranges::find(GetNews(), NewsType::Economy, &NewsItem::type);
			fmt::print(stderr, "STRINGS news {} {}\n", static_cast<int>(item->style), Hex(item->GetStatusText()));
		}
	}
}

/** Which characters each filter of an edit box takes: runs of taken ones, up to the private use area's end. */
static void ValidCharacters()
{
	for (CharSetFilter filter : {CS_ALPHANUMERAL, CS_NUMERAL, CS_NUMERAL_SPACE, CS_NUMERAL_SIGNED, CS_ALPHA, CS_HEXADECIMAL}) {
		std::string runs;
		bool taken = false;
		for (char32_t c = 0; c <= 0xF900; c++) {
			if (IsValidChar(c, filter) == taken) continue;
			taken = !taken;
			runs += fmt::format(" {}{:x}", taken ? '+' : '-', static_cast<uint32_t>(c));
		}
		fmt::print(stderr, "STRINGS valid {}{}\n", static_cast<int>(filter), runs);
	}
}

static bool StringsScenario(std::span<std::string_view> args)
{
	if (args.size() != 1) return false;
	ValidCharacters();
	Languages();
	CurrencyChanges();
	fmt::print(stderr, "STRINGS complete\n");
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("strings_scenario", StringsScenario);
}
