/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file strings-console.cpp Language packs, collation, text search, the text cursor, string filters, currencies and formatted strings. */
#include "stdafx.h"
#include "cargotype.h"
#include "company_base.h"
#include "company_cmd.h"
#include "company_func.h"
#include "console_internal.h"
#include "core/backup_type.hpp"
#include "core/format.hpp"
#include "core/utf8.hpp"
#include "currency.h"
#include "depot_cmd.h"
#include "engine_type.h"
#include "engine_cmd.h"
#include "group_cmd.h"
#include "industry.h"
#include "language.h"
#include "news_gui.h"
#include "openttd.h"
#include "rev.h"
#include "settings_type.h"
#include "signs_cmd.h"
#include "station_base.h"
#include "station_cmd.h"
#include "string_base.h"
#include "string_func.h"
#include "stringfilter_type.h"
#include "strings_func.h"
#include "timer/timer.h"
#include "timer/timer_game_calendar.h"
#include "town.h"
#include "town_cmd.h"
#include "vehicle_cmd.h"
#include "viewport_func.h"
#include "waypoint_cmd.h"
#include "command-fixture.hpp"
#include "clock-fixture.hpp"
#include "depot-sign-fixture.hpp"
#include "table/control_codes.h"
#include "table/strings.h"

extern uint ConvertSpeedToDisplaySpeed(uint speed, VehicleType type);
extern uint ConvertDisplaySpeedToSpeed(uint speed, VehicleType type);

#ifdef WITH_RUST
#include "rust/language_ffi.h"
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang.header; }
static std::string_view Text(const RustVector<uint8_t> &text) { return RustBytesView(text); }
static void Assign(RustVector<uint8_t> &text, std::string_view value) { RustBytesAssign(text, value); }
extern "C" LoadedLanguagePack _langpack;
static std::string_view GetEllipsis() { return RustBytesView(_langpack.ellipsis); }
static bool IsReasonablyFinished(const LanguagePackHeader &header) { return openttd_rust_language_is_reasonably_finished(header) != 0; }
#else
static const LanguagePackHeader &Header(const LanguageMetadata &lang) { return lang; }
static std::string_view Text(const std::string &text) { return text; }
static void Assign(std::string &text, std::string_view value) { text = value; }
static bool IsReasonablyFinished(const LanguagePackHeader &header) { return header.IsReasonablyFinished(); }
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

/* ---- Formatted strings ---- */

/** More parameters than any string takes. */
using Parameters = std::array<StringParameter, 20>;
static constexpr size_t VALUE_SETS = 3;

static std::string Code(char32_t code)
{
	auto [data, length] = EncodeUtf8(code);
	return std::string{data, length};
}

/** The two games' revisions differ. */
static std::string WithoutRevision(std::string text)
{
	for (size_t pos; (pos = text.find(_openttd_revision)) != std::string::npos;) text.replace(pos, _openttd_revision.size(), "<REV>");
	return text;
}

/** The values, one for each set, of a parameter that a string reads with the code \a type; \a previous is the code of the parameter before it. */
static std::array<StringParameter, VALUE_SETS> Values(char32_t type, char32_t previous)
{
	auto all = [](auto a, auto b, auto c) { return std::array<StringParameter, VALUE_SETS>{StringParameter{static_cast<uint64_t>(a)}, StringParameter{static_cast<uint64_t>(b)}, StringParameter{static_cast<uint64_t>(c)}}; };
	switch (type) {
		case 0: // The second parameter of a code that takes two, or one that no code reads.
			switch (previous) {
				case SCC_DEPOT_NAME: return all(0, 1, UINT16_MAX);
				case SCC_DECIMAL: return all(2, 0, 19);
				case SCC_ZEROFILL_NUM: return all(5, 0, 20);
				case SCC_CARGO_TINY: case SCC_CARGO_SHORT: case SCC_CARGO_LONG: return all(8, 0, -250);
				default: return all(3, 3, 3);
			}
		case SCC_RAW_STRING_POINTER: return {StringParameter{"a text"sv}, StringParameter{""sv}, StringParameter{std::string_view{"\xEE\x81\x89 coloured \xC3\xA9"}}};
		case SCC_STRING: return all(STR_JUST_NOTHING, STR_EMPTY, STR_UNDEFINED);
		case SCC_STRING1: case SCC_STRING2: case SCC_STRING3: case SCC_STRING4: case SCC_STRING5: case SCC_STRING6: case SCC_STRING7:
			return all(STR_JUST_COMMA, STR_JUST_NOTHING, STR_JUST_RAW_STRING);
		case SCC_BYTES: return all(1536, 0, INT64_C(5) << 32);
		case SCC_CARGO_TINY: case SCC_CARGO_SHORT: case SCC_CARGO_LONG: return all(0, 5, INVALID_CARGO);
		case SCC_CARGO_LIST: return all(0x7, 0, UINT64_MAX);
		case SCC_DATE_TINY: case SCC_DATE_SHORT: case SCC_DATE_LONG: case SCC_DATE_ISO: return all(700000, 0, 1826212865);
		case SCC_VELOCITY: return all(PackVelocity(100, VEH_TRAIN), PackVelocity(0, VEH_SHIP), PackVelocity(UINT32_MAX, VEH_AIRCRAFT));
		case SCC_DEPOT_NAME: return all(VEH_AIRCRAFT, VEH_AIRCRAFT, VEH_AIRCRAFT); // Any other type reads the depot, which must exist.
		case SCC_COMPANY_NAME: case SCC_COMPANY_NUM: case SCC_PRESIDENT_NAME: return all(0, 1, UINT8_MAX);
		case SCC_ENGINE_NAME: case SCC_GROUP_NAME: case SCC_INDUSTRY_NAME: case SCC_SIGN_NAME: case SCC_STATION_NAME: case SCC_TOWN_NAME: case SCC_WAYPOINT_NAME: return all(0, 1, UINT16_MAX);
		case SCC_VEHICLE_NAME: return all(0, 1, UINT32_MAX);
		case SCC_COLOUR: return all(3, 0, 200);
		case SCC_STATION_FEATURES: return all(0x1F, 0, UINT8_MAX);
		default: return all(1234567, 0, -7654321);
	}
}

/** Fill \a params with one set of the values that \a types ask for. */
static void Fill(Parameters &params, const std::array<char32_t, std::tuple_size_v<Parameters>> &types, size_t set)
{
	for (size_t i = 0; i < params.size(); i++) params[i] = Values(types[i], i == 0 ? 0 : types[i - 1])[set];
}

/** Learn which code reads each parameter of a string, from the types that the formatter leaves in them. */
static std::array<char32_t, std::tuple_size_v<Parameters>> LearnTypes(StringID string, size_t set)
{
	std::array<char32_t, std::tuple_size_v<Parameters>> types{};
	for (int round = 0; round < 6; round++) {
		Parameters params;
		if (round == 0) {
			/* No code goes wrong with a 3: an aircraft depot, STR_JUST_NOTHING, and a valid number of digits. */
			for (auto &param : params) param = StringParameter{static_cast<uint64_t>(3)};
		} else {
			Fill(params, types, set);
		}
		static_cast<void>(GetStringWithArgs(string, params));
		auto old = types;
		std::ranges::transform(params, types.begin(), &StringParameter::type);
		if (types == old) break;
	}
	return types;
}

/** The parameters of every string with each set of values, by StringID. */
static std::map<StringID, std::array<Parameters, VALUE_SETS>> _learned;

/** Format every string of the current language; in full for the first one, else a hash of 64 strings. */
static void EveryString(std::string_view iso, const LanguagePackHeader &header)
{
	const bool learn = _learned.empty();
	uint64_t hash = 0xCBF29CE484222325;
	size_t count = 0;
	for (uint tab = 0; tab < TEXT_TAB_END; tab++) {
		for (uint i = 0; i < header.offsets[tab]; i++) {
			const StringID string = MakeStringID(static_cast<StringTab>(tab), StringIndexInTab{i});
			auto &sets = _learned[string];
			for (size_t set = 0; set < VALUE_SETS; set++) {
				if (learn) Fill(sets[set], LearnTypes(string, set), set);
				PrepareArgsForNextRun(sets[set]);
				const std::string text = WithoutRevision(GetStringWithArgs(string, sets[set]));
				std::string types;
				for (const auto &param : sets[set]) if (param.type != 0) types += fmt::format(" {}:{:x}", &param - sets[set].data(), static_cast<uint32_t>(param.type));
				Hash(hash, text);
				Hash(hash, types);
				if (learn) fmt::print(stderr, "STRINGS text {} {} {}{}\n", string, set, Hex(text), types);
			}
			if (++count % 64 == 0) fmt::print(stderr, "STRINGS formatted {} {} {:016x}\n", iso, count, hash);
		}
	}
	fmt::print(stderr, "STRINGS formatted {} {} {:016x}\n", iso, count, hash);
	std::string order;
	for (const CargoSpec *cs : _sorted_cargo_specs) order += fmt::format(" {}", cs->Index());
	fmt::print(stderr, "STRINGS cargoes {}{}\n", iso, order);
}

/** Format the codes of \a text with \a args. */
template <typename... Args>
static void Crafted(std::string_view name, std::string_view text, Args &&... args)
{
	auto params = MakeParameters(text, std::forward<Args>(args)...);
	const std::string result = WithoutRevision(GetStringWithArgs(STR_JUST_RAW_STRING, params));
	std::string types;
	for (const auto &param : params) types += fmt::format(" {:x}", static_cast<uint32_t>(param.type));
	fmt::print(stderr, "STRINGS crafted {} {}{}\n", name, Hex(result), types);
}

/** Texts with missing, wrong and repeated parameters, and codes that end too early. */
static void CraftedTexts()
{
	const std::string comma = Code(SCC_COMMA), num = Code(SCC_NUM), first = Code(SCC_ARG_INDEX) + '\0', raw = Code(SCC_RAW_STRING_POINTER);
	const uint64_t n = 1234;
	Crafted("missing", "<" + comma + ">");
	Crafted("missing-second", comma + " " + comma, n);
	Crafted("missing-digits", Code(SCC_DECIMAL) + "|", n);
	Crafted("text-as-number", "<" + comma + ">", "text"sv);
	Crafted("number-as-text", "<" + raw + ">", n);
	Crafted("nothing", "<" + comma + raw + ">", std::monostate{}, std::monostate{});
	Crafted("same-code-again", comma + first + comma, n);
	Crafted("other-code-again", comma + first + num + "|", n);
	Crafted("nested-raw", "<" + raw + ">" + comma, "[" + comma + "]", n, n + 1);
	Crafted("revision", Code(SCC_REVISION));
	Crafted("no-meaning", Code(0xE1F0) + Code(SCC_CONTROL_END) + Code(SCC_SPRITE_START));
	Crafted("malformed", "a\xFF\xC3 \xE2\x82 z\xED\xA0\x80"sv);
	/* Colours, wrapped and not. */
	const std::string red = Code(SCC_RED), push = Code(SCC_PUSH_COLOUR), pop = Code(SCC_POP_COLOUR);
	Crafted("colour", "a" + red + "b");
	Crafted("colour-wrapped", "a" + push + red + "b" + pop);
	Crafted("colour-popped", "a" + push + red + "b" + pop + pop);
	Crafted("colour-after", push + red + pop + Code(SCC_BLACK));
	for (uint64_t colour : {0, 15, 16, 17, 255}) Crafted("colour-code", Code(SCC_COLOUR) + "x", colour);
	/* Choice lists. */
	const std::string gender = Code(SCC_GENDER_LIST), plural = Code(SCC_PLURAL_LIST);
	const std::string three = "\x03\x01\x02\x03" "abbccc"s;
	Crafted("gender", gender + '\0' + three + comma, n);
	Crafted("gender-of-text", gender + '\0' + three + raw, Code(SCC_GENDER_INDEX) + "\x02word");
	Crafted("gender-of-text-9", gender + '\0' + three + raw, Code(SCC_GENDER_INDEX) + "\x09word");
	Crafted("gender-out-of-range", gender + '\x05' + three, n);
	Crafted("gender-cut", gender);
	Crafted("gender-list-cut", gender + '\0' + "\x03\x01", n);
	Crafted("gender-text-cut", gender + '\0' + "\x02\x05\x05" "ab", n);
	Crafted("plural-out-of-range", plural + '\0' + '\x05' + three + "|", n);
	Crafted("plural-of-text", plural + '\0' + '\0' + three + "|" + raw, "text"sv);
	Crafted("plural-cut", plural + '\0', n);
	Crafted("plural-list-cut", plural + '\0' + '\0' + "\x03\x01", n);
	Crafted("plural-text-cut", plural + '\0' + '\0' + "\x02\x05\x05" "ab", uint64_t{2});
	for (int form = 0; form < 15; form++) {
		std::string chosen;
		auto choose = [&](int64_t value) { chosen += GetString(STR_JUST_RAW_STRING, plural + static_cast<char>(form) + '\0' + "\x05\x01\x01\x01\x01\x01" "01234", static_cast<uint64_t>(value)); };
		for (int64_t value = 0; value <= 200; value++) choose(value);
		for (int64_t value : {INT64_C(-1), INT64_C(-11), INT64_C(1000001), INT64_C(1000011), INT64_MAX, INT64_MIN}) choose(value);
		fmt::print(stderr, "STRINGS plural {} {}\n", form, chosen);
	}
	/* Cases. */
	const std::string cases = Code(SCC_SWITCH_CASE);
	Crafted("case-default", cases + "\x01\x02\x03\0one\x03\0two"s);
	Crafted("case-cut", cases + "\x01\x02\x09\0one"s);
	Crafted("case-length-cut", cases + "\x01\x02\x03"s);
	Crafted("case-set", Code(SCC_SET_CASE) + "\x01" + Code(SCC_STRING) + Code(SCC_SET_CASE), STR_JUST_NOTHING);
	/* Strings in strings. */
	for (char32_t code = SCC_STRING1; code <= SCC_STRING7; code++) Crafted("string-n", Code(code) + "|" + comma, STR_JUST_COMMA, n, n + 1, n + 2);
	Crafted("string-takes-none", Code(SCC_STRING), STR_JUST_COMMA, n);
	Crafted("string-null", Code(SCC_STRING), STR_NULL);
	Crafted("inline", Code(SCC_NEWGRF_STRINL) + Code(STR_JUST_COMMA) + "|" + Code(SCC_NEWGRF_STRINL), n);
	Crafted("string-id", Code(SCC_NEWGRF_PRINT_WORD_STRING_ID) + "|" + Code(SCC_NEWGRF_PRINT_WORD_STRING_ID), STR_JUST_COMMA, n);
	Crafted("town-name-missing", Code(SCC_STRING) + "|", SPECSTR_TOWNNAME_START);
	Crafted("company-name-missing", Code(SCC_STRING) + "|", SPECSTR_COMPANY_NAME_START);
	Crafted("town-name-text", Code(SCC_STRING1) + "|", SPECSTR_TOWNNAME_START, "text"sv);
	/* Encoded strings: a script's string needs a script, so its codes only appear where they are refused. */
	const std::string encoded = Code(SCC_ENCODED_INTERNAL), sep = Code(SCC_RECORD_SEPARATOR), number = Code(SCC_ENCODED_NUMERIC), text = Code(SCC_ENCODED_STRING);
	auto id = [](StringID string) { return fmt::format("{:x}", string); };
	Crafted("encoded", encoded + id(STR_JUST_COMMA) + sep + number + "4D2");
	Crafted("encoded-text", encoded + id(STR_JUST_RAW_STRING) + sep + text + "a " + comma + sep + number + "7");
	Crafted("encoded-twice", encoded + id(STR_JUST_RAW_STRING) + sep + text + encoded + id(STR_JUST_COMMA));
	Crafted("encoded-empty", encoded + id(STR_JUST_COMMA) + sep);
	Crafted("encoded-unknown", encoded + id(STR_JUST_COMMA) + sep + "?4D2");
	Crafted("encoded-no-separator", "a" + encoded + id(STR_JUST_COMMA) + "|rest");
	Crafted("encoded-no-number", encoded + sep + number + "1");
	Crafted("encoded-too-large", encoded + "123456789" + sep + number + "1");
	Crafted("encoded-negative", encoded + id(STR_JUST_COMMA) + sep + number + "-5");
	Crafted("encoded-script-id", Code(SCC_ENCODED) + "FFFFF" + sep + "rest");
	Crafted("encoded-script-sub-id", encoded + id(STR_JUST_COMMA) + sep + Code(SCC_ENCODED) + "FFFFF" + sep + "rest");
	/* The codes of NewGRF texts, each in place of the game's own. */
	for (char32_t code = SCC_NEWGRF_FIRST; code <= SCC_NEWGRF_LAST; code++) {
		if (code == SCC_NEWGRF_PRINT_WORD_STRING_ID || code == SCC_NEWGRF_STRINL) continue;
		Crafted(fmt::format("newgrf-{:x}", static_cast<uint32_t>(code)), "<" + Code(code) + "x>", uint64_t{5}, uint64_t{1234});
	}
	/* More parameters than a call keeps on the stack, and a second run that keeps the types of the first. */
	std::vector<StringParameter> many;
	std::string commas;
	many.emplace_back(""sv);
	for (uint64_t i = 0; i < 30; i++) {
		many.emplace_back(i);
		commas += comma;
	}
	many[0] = StringParameter{commas + num};
	for (int run = 0; run < 2; run++) fmt::print(stderr, "STRINGS many {} {}\n", run, Hex(GetStringWithArgs(STR_JUST_RAW_STRING, many)));
	fmt::print(stderr, "STRINGS many-other {}\n", Hex(GetStringWithArgs(STR_JUST_COMMA, std::span{many}.subspan(1))));
	fmt::print(stderr, "STRINGS many-raw {}\n", Hex(GetStringWithArgs(STR_JUST_INT, std::span{many}.subspan(1))));
	std::string appended = "before ";
	AppendStringInPlace(appended, STR_JUST_NOTHING);
	auto params = MakeParameters(n);
	AppendStringWithArgsInPlace(appended, STR_JUST_COMMA, params);
	fmt::print(stderr, "STRINGS appended {}\n", Hex(appended));
	/* Generated names. */
	for (uint32_t seed : {0U, 0x12345678U, 0x9ABCDEF0U, UINT32_MAX}) {
		for (StringID string = SPECSTR_TOWNNAME_START; string < SPECSTR_TOWNNAME_END; string++) fmt::print(stderr, "STRINGS generated {:x} {}\n", string, Hex(GetString(string, seed)));
		for (StringID string = SPECSTR_COMPANY_NAME_START; string < SPECSTR_COMPANY_NAME_END; string++) fmt::print(stderr, "STRINGS generated {:x} {}\n", string, Hex(GetString(string, seed)));
		for (LandscapeType landscape : {LandscapeType::Temperate, LandscapeType::Toyland}) {
			AutoRestoreBackup backup(_settings_game.game_creation.landscape, landscape);
			for (StringID string : {SPECSTR_SILLY_NAME, SPECSTR_ANDCO_NAME, SPECSTR_PRESIDENT_NAME}) fmt::print(stderr, "STRINGS generated {:x} {}\n", string, Hex(GetString(string, seed)));
		}
	}
	for (uint16_t silly = 0; silly < 14; silly++) fmt::print(stderr, "STRINGS generated silly {}\n", Hex(GetString(SPECSTR_SILLY_NAME, silly)));
	/* Accepted cargo. */
	for (uint amount : {0U, 1U, 7U, 8U}) {
		CargoArray acceptance{};
		for (CargoType cargo : {0, 3, 5}) acceptance[cargo] = amount + cargo * (amount != 0);
		auto line = BuildCargoAcceptanceString(acceptance, STR_LAND_AREA_INFORMATION_CARGO_ACCEPTED);
		fmt::print(stderr, "STRINGS accepted {} {}\n", amount, line.has_value() ? Hex(*line) : "none");
	}
}

/** One line of the texts that \a code gives for \a values. */
static void Row(std::string_view name, char32_t code, std::span<const int64_t> values)
{
	std::string row;
	for (int64_t value : values) row += " " + Hex(GetString(STR_JUST_RAW_STRING, Code(code), static_cast<uint64_t>(value)));
	fmt::print(stderr, "STRINGS number {}{}\n", name, row);
}

/** Numbers, bytes, units of every system, currencies, separators and speeds. */
static void Numbers()
{
	static const int64_t VALUES[] = {0, 1, 2, 3, 4, 5, 7, 9, 10, 15, 49, 50, 51, 99, 100, 101, 999, 1000, 1001, 12345, 999999, 1000000, 123456789, INT64_C(9999999999), INT64_C(999999999999999999), INT64_MAX, -1, -2, -5, -10, -50, -999, -1000, -123456, INT64_MIN + 1, INT64_MIN};
	for (char32_t code : {SCC_COMMA, SCC_NUM, SCC_HEX}) Row(fmt::format("{:x}", static_cast<uint32_t>(code)), code, VALUES);
	std::vector<int64_t> bytes{0, 1};
	for (int shift = 0; shift < 63; shift += 10) {
		for (int64_t factor : {1, 10, 100, 1000}) {
			if (factor > INT64_MAX >> shift) continue;
			for (int64_t near : {-1, 0, 1, 57, 512}) if (int64_t value = (factor << shift) + near; value >= 0) bytes.push_back(value);
		}
	}
	bytes.push_back(INT64_MAX);
	Row("bytes", SCC_BYTES, bytes);
	for (int digits = 0; digits < 20; digits++) {
		std::string row;
		for (int64_t value : VALUES) row += " " + Hex(GetString(STR_JUST_RAW_STRING, Code(SCC_DECIMAL) + Code(SCC_ZEROFILL_NUM), static_cast<uint64_t>(value), digits, static_cast<uint64_t>(value), digits));
		fmt::print(stderr, "STRINGS decimal {}{}\n", digits, row);
	}

	auto &locale = _settings_game.locale;
	auto systems = [](std::string_view name, uint8_t &setting, uint8_t count, std::initializer_list<char32_t> codes) {
		AutoRestoreBackup backup(setting, setting);
		for (setting = 0; setting < count; setting++) for (char32_t code : codes) Row(fmt::format("{} {} {:x}", name, setting, static_cast<uint32_t>(code)), code, VALUES);
	};
	systems("power", locale.units_power, 3, {SCC_POWER, SCC_POWER_TO_WEIGHT});
	systems("weight", locale.units_weight, 3, {SCC_WEIGHT_SHORT, SCC_WEIGHT_LONG, SCC_POWER_TO_WEIGHT});
	systems("volume", locale.units_volume, 3, {SCC_VOLUME_SHORT, SCC_VOLUME_LONG});
	systems("force", locale.units_force, 3, {SCC_FORCE});
	systems("height", locale.units_height, 4, {SCC_HEIGHT});
	for (uint8_t setting = 0; setting < 3; setting++) {
		AutoRestoreBackup weight(locale.units_weight, setting);
		AutoRestoreBackup volume(locale.units_volume, setting);
		for (CargoType cargo = 0; cargo < NUM_CARGO; cargo++) {
			if (!CargoSpec::Get(cargo)->IsValid()) continue;
			std::string row;
			for (char32_t code : {SCC_CARGO_TINY, SCC_CARGO_SHORT, SCC_CARGO_LONG}) for (int64_t amount : {0, 1, 2, 17, 1000, -3}) row += " " + Hex(GetString(STR_JUST_RAW_STRING, Code(code), cargo, static_cast<uint64_t>(amount)));
			fmt::print(stderr, "STRINGS cargo {} {}{}\n", setting, cargo, row);
		}
	}
	for (uint64_t cargo : {63, 64, 200, 254, 255}) for (char32_t code : {SCC_CARGO_TINY, SCC_CARGO_SHORT, SCC_CARGO_LONG}) if (cargo >= NUM_CARGO) Crafted("cargo-invalid", Code(code), cargo, uint64_t{1});

	for (TimekeepingUnits units : {TKU_CALENDAR, TKU_WALLCLOCK}) {
		AutoRestoreBackup backup(_settings_game.economy.timekeeping_units, units);
		for (char32_t code : {SCC_UNITS_DAYS_OR_SECONDS, SCC_UNITS_MONTHS_OR_MINUTES, SCC_UNITS_YEARS_OR_PERIODS, SCC_UNITS_YEARS_OR_MINUTES}) {
			for (GameMode mode : {GM_NORMAL, GM_MENU}) {
				AutoRestoreBackup game_mode(_game_mode, mode);
				AutoRestoreBackup newgame(_settings_newgame.economy.timekeeping_units, units == TKU_CALENDAR ? TKU_WALLCLOCK : TKU_CALENDAR);
				Row(fmt::format("time {} {} {:x}", static_cast<int>(units), static_cast<int>(mode), static_cast<uint32_t>(code)), code, VALUES);
			}
		}
		for (uint8_t system = 0; system < 5; system++) {
			AutoRestoreBackup velocity(locale.units_velocity, system);
			AutoRestoreBackup nautical(locale.units_velocity_nautical, static_cast<uint8_t>(4 - system));
			for (VehicleType type : {VEH_TRAIN, VEH_ROAD, VEH_SHIP, VEH_AIRCRAFT}) {
				std::string row;
				for (uint speed : {0U, 1U, 2U, 5U, 9U, 10U, 16U, 17U, 100U, 101U, 159U, 160U, 999U, 1609U, 65535U, 1000000U, 268435456U, 429496730U, UINT32_MAX}) {
					row += fmt::format(" {},{},{},{},", ConvertSpeedToDisplaySpeed(speed, type), ConvertDisplaySpeedToSpeed(speed, type), ConvertKmhishSpeedToDisplaySpeed(speed, type), ConvertDisplaySpeedToKmhishSpeed(speed, type));
					row += Hex(GetString(STR_JUST_RAW_STRING, Code(SCC_VELOCITY), PackVelocity(speed, type)));
				}
				row += " " + Hex(GetString(STR_JUST_RAW_STRING, Code(SCC_VELOCITY), UINT64_C(0x00FFFFFF00000064)));
				fmt::print(stderr, "STRINGS speed {} {} {}{}\n", static_cast<int>(units), system, static_cast<int>(type), row);
			}
		}
	}

	std::vector<int64_t> money;
	for (int64_t near : {INT64_C(0), INT64_C(1000), INT64_C(1000000), INT64_C(1000000000), INT64_C(1000000000000), INT64_C(1000000000000000), INT64_C(1000000000000000000)}) {
		for (int64_t offset : {INT64_C(-500000000), INT64_C(-500000001), INT64_C(-500000), INT64_C(-500001), INT64_C(-500), INT64_C(-501), INT64_C(-1), INT64_C(0), INT64_C(1), INT64_C(499), INT64_C(500)}) money.push_back(near + offset);
	}
	for (int64_t value : {INT64_MAX, INT64_MAX / 2, INT64_MIN, INT64_MIN + 1}) money.push_back(value);
	auto currency = [&](std::string_view name) { for (char32_t code : {SCC_CURRENCY_SHORT, SCC_CURRENCY_LONG}) Row(fmt::format("{} {:x}", name, static_cast<uint32_t>(code)), code, money); };
	{
		AutoRestoreBackup backup(locale.currency, locale.currency);
		for (locale.currency = 0; locale.currency < CURRENCY_END; locale.currency++) currency(fmt::format("currency {}", locale.currency));
	}
	{
		AutoRestoreBackup game_mode(_game_mode, GM_MENU);
		AutoRestoreBackup backup(_settings_newgame.locale.currency, static_cast<uint8_t>(CURRENCY_JPY));
		currency("menu");
	}
	Assign(_currency_specs[locale.currency].separator, "~");
	currency("own-separator");
	{
		const std::string decimal{Text(locale.digit_decimal_separator)}, group{Text(locale.digit_group_separator)}, group_currency{Text(locale.digit_group_separator_currency)};
		Assign(locale.digit_decimal_separator, "dec");
		Assign(locale.digit_group_separator, "\xC2\xA0");
		Assign(locale.digit_group_separator_currency, "a longer separator than a short string");
		currency("separators");
		Row("separators", SCC_COMMA, VALUES);
		Row("separators bytes", SCC_BYTES, bytes);
		Crafted("separators-decimal", Code(SCC_DECIMAL), uint64_t{1234567}, 3);
		Assign(locale.digit_decimal_separator, decimal);
		Assign(locale.digit_group_separator, group);
		Assign(locale.digit_group_separator_currency, group_currency);
	}
	Assign(_currency_specs[locale.currency].separator, "");
}

/** The name of every object: those of the pools' first IDs that have one. */
static void PrintNames(std::string_view iso)
{
	auto print = [iso](std::string_view kind, StringID string, uint first, uint count) {
		for (uint id = first; id < first + count; id++) {
			const std::string name = GetString(string, id);
			if (!name.empty() && name != GetString(STR_UNKNOWN_STATION)) fmt::print(stderr, "STRINGS name {} {} {} {}\n", iso, kind, id, Hex(name));
		}
	};
	print("company", STR_COMPANY_NAME, 0, MAX_COMPANIES);
	print("company-number", STR_COMPANY_NAME_COMPANY_NUM, 0, MAX_COMPANIES);
	print("president", STR_PRESIDENT_NAME, 0, MAX_COMPANIES);
	print("town", STR_TOWN_NAME, 0, 512);
	print("station", STR_STATION_NAME, 0, 1024);
	print("waypoint", STR_WAYPOINT_NAME, 0, 1024);
	print("vehicle", STR_VEHICLE_NAME, 0, 8192);
	print("group", STR_GROUP_NAME, 0, 512);
	print("engine", STR_ENGINE_NAME, 0, 512);
	print("industry", STR_INDUSTRY_NAME, 0, 512);
	print("sign", STR_SIGN_NAME, 0, 64);
	for (const Depot *depot : FixtureDepots()) {
		for (VehicleType type : {VEH_TRAIN, VEH_ROAD, VEH_SHIP}) fmt::print(stderr, "STRINGS name {} depot {}:{} {}\n", iso, depot->index.base(), static_cast<int>(type), Hex(GetString(STR_DEPOT_NAME, type, depot->index)));
	}
	for (const Station *st : Station::Iterate()) fmt::print(stderr, "STRINGS name {} hangar {} {}\n", iso, st->index.base(), Hex(GetString(STR_DEPOT_NAME, VEH_AIRCRAFT, st->index)));
}

/** Names of the objects of a saved game, their own and custom ones, in English and in a language with cases. */
static void Names()
{
	auto need = [](std::string_view what, bool done) {
		fmt::print(stderr, "STRINGS made {} {}\n", what, done);
		if (!done) std::abort();
	};
	const LanguageMetadata *start = _current_language;
	const Company *company = *Company::Iterate().begin();
	AutoRestoreBackup current(_current_company, company->index);
	TileIndex tile = TileXY(Map::SizeX() / 2, Map::SizeY() / 2);
	const DoCommandFlags execute = DoCommandFlag::Execute;
	auto [placed, plain_sign] = CommandProc<CMD_PLACE_SIGN>::Run(execute, tile, "");
	auto [placed_named, sign] = CommandProc<CMD_PLACE_SIGN>::Run(execute, tile, "A sign \xC3\xA9");
	need("sign", placed.Succeeded() && placed_named.Succeeded());
	auto [created, group] = CommandProc<CMD_CREATE_GROUP>::Run(execute, VEH_TRAIN, GroupID::Invalid());
	need("group", created.Succeeded());

	for (bool custom : {false, true}) {
		if (custom) {
			need("company", CommandProc<CMD_RENAME_COMPANY>::Run(execute, "Custom & Co").Succeeded());
			need("president", CommandProc<CMD_RENAME_PRESIDENT>::Run(execute, "Custom President").Succeeded());
			need("group-name", CommandProc<CMD_ALTER_GROUP>::Run(execute, AlterGroupMode::Rename, group, GroupID::Invalid(), "Custom group").Succeeded());
			bool vehicle = false, vehicle_in_group = false;
			for (uint id = 0; id < 8192 && !(vehicle && vehicle_in_group); id++) {
				if (GetString(STR_VEHICLE_NAME, id).empty()) continue;
				if (!vehicle) {
					vehicle = CommandProc<CMD_RENAME_VEHICLE>::Run(execute, VehicleID{id}, "Custom vehicle").Succeeded();
				} else {
					vehicle_in_group = std::get<0>(CommandProc<CMD_ADD_VEHICLE_GROUP>::Run(execute, group, VehicleID{id}, false, {})).Succeeded();
				}
			}
			need("vehicle", vehicle && vehicle_in_group);
			bool station = false, waypoint = false, depot = false, engine = false;
			for (uint16_t id = 0; id < 1024; id++) {
				if (!station && Station::IsValidID(id)) station = CommandProc<CMD_RENAME_STATION>::Run(execute, StationID{id}, "Custom station").Succeeded();
				if (!waypoint && !GetString(STR_WAYPOINT_NAME, id).empty()) waypoint = CommandProc<CMD_RENAME_WAYPOINT>::Run(execute, StationID{id}, "Custom waypoint").Succeeded();
			}
			for (const Depot *d : FixtureDepots()) if (!depot) depot = CommandProc<CMD_RENAME_DEPOT>::Run(execute, d->index, "Custom depot").Succeeded();
			_current_company = OWNER_DEITY;
			const bool town = CommandProc<CMD_RENAME_TOWN>::Run(execute, TownID{0}, "Custom town").Succeeded();
			_current_company = company->index;
			for (uint16_t id = 0; id < 512; id++) if (!engine) engine = CommandProc<CMD_RENAME_ENGINE>::Run(execute, EngineID{id}, "Custom engine").Succeeded();
			fmt::print(stderr, "STRINGS made others {} {} {} {} {}\n", station, waypoint, depot, engine, town);
		}
		for (std::string_view iso : {"en_GB"sv, "pl_PL"sv}) {
			auto lang = std::ranges::find(_languages, iso, [](const LanguageMetadata &lang) { return std::string_view{Header(lang).isocode}; });
			need("language", lang != _languages.end() && ReadLanguagePack(&*lang));
			ClearAllCachedNames();
			PrintNames(fmt::format("{}{}", iso, custom ? "-custom" : ""));
			PrintNames(fmt::format("{}{}-cached", iso, custom ? "-custom" : ""));
		}
	}
	if (!ReadLanguagePack(start)) std::abort();
	ClearAllCachedNames();
	fmt::print(stderr, "STRINGS complete\n");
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
			header.num_genders, header.num_cases, IsReasonablyFinished(header));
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
		EveryString(iso, header);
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
	if (args.size() == 2 && args[1] == "names") {
		Names();
		return true;
	}
	if (args.size() != 1) return false;
	ValidCharacters();
	EveryString("start", Header(*_current_language));
	CraftedTexts();
	Numbers();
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
