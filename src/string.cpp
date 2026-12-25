/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file string.cpp Handling of strings (std::string/std::string_view). */

#include "stdafx.h"
#include "error_func.h"
#include "string_func.h"
#include "string_base.h"
#include "core/utf8.hpp"
#include "core/string_inplace.hpp"
#include "rust/string_services.h"

#	include "rust/byte_strings_ffi.h"
#	include "rust/string_ffi.h"
#	include "rust/string_validation_ffi.h"

#include "table/control_codes.h"

#ifdef WITH_UNISCRIBE
#	include "os/windows/string_uniscribe.h"
#endif

#if defined(WITH_COCOA)
#	include "os/macosx/string_osx.h"
#endif

#include "safeguards.h"


/** Bind native string storage before ordinary game/tool entries. */
static const bool _rust_string_append_bound = [] {
	openttd_rust_string_append_bind(RustStringAppend);
	return true;
}();

static_assert(CHAR_BIT == 8 && sizeof(int) == sizeof(int32_t));
static_assert(StringIterator::ITER_CHARACTER == 0 && StringIterator::ITER_WORD == 1 && StringIterator::END == SIZE_MAX);
static_assert(CS_ALPHANUMERAL == 0 && CS_NUMERAL == 1 && CS_NUMERAL_SPACE == 2 && CS_NUMERAL_SIGNED == 3 && CS_ALPHA == 4 && CS_HEXADECIMAL == 5);

/** A string_view's bytes as the Rust exports' span pointer. */
static const uint8_t *RustBytes(std::string_view view)
{
	return reinterpret_cast<const uint8_t *>(view.data());
}

/** A string_view as a Rust export's borrowed span. */
static OpenTTDByteSpan RustSpan(std::string_view view)
{
	return {RustBytes(view), view.size()};
}

/**
 * Format a byte array into a continuous hex string.
 * @param data Array to format
 * @return Converted string.
 */
std::string FormatArrayAsHex(std::span<const uint8_t> data)
{
	std::string str;
	str.reserve(data.size() * 2 + 1);
	str.resize(data.size() * 2);
	openttd_rust_bytes_hex_encode(data.data(), data.size(), reinterpret_cast<uint8_t *>(str.data()));
	return str;
}


/**
 * Copies the valid (UTF-8) characters from \c consumer to the \c builder.
 * Depending on the \c settings invalid characters can be replaced with a
 * question mark, as well as determining what characters are deemed invalid.
 *
 * @param builder The destination to write to.
 * @param consumer The string to validate.
 * @param settings The settings for the string validation.
 */
template <class Builder>
static void StrMakeValid(Builder &builder, StringConsumer &consumer, StringValidationSettings settings)
{
	static_assert(sizeof(char32_t) == sizeof(uint32_t));
	static_assert(StringValidationSettings(StringValidationSetting::ReplaceWithQuestionMark).base() == 1);
	static_assert(StringValidationSettings(StringValidationSetting::AllowNewline).base() == 2);
	static_assert(StringValidationSettings(StringValidationSetting::AllowControlCode).base() == 4);
	static_assert(StringValidationSettings(StringValidationSetting::ReplaceTabCrNlWithSpace).base() == 8);
	static_assert(SCC_RECORD_SEPARATOR == 0x1E && SCC_ENCODED == 0xE000 && SCC_ENCODED_INTERNAL == 0xE001 && SCC_ENCODED_NUMERIC == 0xE002 && SCC_ENCODED_STRING == 0xE003);
	static_assert(SCC_SPRITE_START == 0xE200 && SCC_SPRITE_END == 0xE2FF);
	while (consumer.AnyBytesLeft()) {
		auto input = consumer.GetLeftData();
		auto step = openttd_rust_validation_step(reinterpret_cast<const uint8_t *>(input.data()), input.size(), settings.base());
		/* Commit to the real consumer before any possibly throwing builder operation. */
		consumer.Skip(step.consumed);
		if (step.stopped) break;
		if (step.output.length != 0) builder.PutBuffer({reinterpret_cast<const char *>(step.output.bytes), step.output.length});
	}
}

/**
 * Scans the string for invalid characters and replaces them with a
 * question mark '?' (if not ignored).
 * @param str The string to validate.
 * @param settings The settings for the string validation.
 * @note The string must be properly NUL terminated.
 */
void StrMakeValidInPlace(char *str, StringValidationSettings settings)
{
	InPlaceReplacement inplace(std::span(str, strlen(str)));
	StrMakeValid(inplace.builder, inplace.consumer, settings);
	/* Add NUL terminator, if we ended up with less bytes than before */
	if (inplace.builder.AnyBytesUnused()) inplace.builder.PutChar('\0');
}

/**
 * Scans the string for invalid characters and replaces them with a
 * question mark '?' (if not ignored).
 * @param str The string to validate.
 * @param settings The settings for the string validation.
 * @note The string must be properly NUL terminated.
 */
void StrMakeValidInPlace(std::string &str, StringValidationSettings settings)
{
	if (str.empty()) return;

	InPlaceReplacement inplace(std::span(str.data(), str.size()));
	StrMakeValid(inplace.builder, inplace.consumer, settings);
	str.erase(inplace.builder.GetBytesWritten(), std::string::npos);
}

/**
 * Copies the valid (UTF-8) characters from \c str to the returned string.
 * Depending on the \c settings invalid characters can be replaced with a
 * question mark, as well as determining what characters are deemed invalid.
 * @param str The string to validate.
 * @param settings The settings for the string validation.
 */
std::string StrMakeValid(std::string_view str, StringValidationSettings settings)
{
	std::string result;
	StringBuilder builder(result);
	StringConsumer consumer(str);
	StrMakeValid(builder, consumer, settings);
	return result;
}

/**
 * Checks whether the given string is valid, i.e. contains only
 * valid (printable) characters and is properly terminated.
 * @note std::span is used instead of std::string_view as we are validating fixed-length string buffers, and
 * std::string_view's constructor will assume a C-string that ends with a NUL terminator, which is one of the things
 * we are checking.
 * @param str Span of chars to validate.
 */
bool StrValid(std::span<const char> str)
{
	return openttd_rust_validation_valid(reinterpret_cast<const uint8_t *>(str.data()), str.size()) != 0;
}

/**
 * Trim the spaces from given string in place, i.e. the string buffer that
 * is passed will be modified whenever spaces exist in the given string.
 * When there are spaces at the begin, the whole string is moved forward
 * and when there are spaces at the back the '\0' termination is moved.
 * @param str The string to perform the in place trimming on.
 */
void StrTrimInPlace(std::string &str)
{
	auto set = StringConsumer::WHITESPACE_NO_NEWLINE;
	auto result = openttd_rust_bytes_trim(reinterpret_cast<const uint8_t *>(str.data()), str.size(),
		reinterpret_cast<const uint8_t *>(set.data()), set.size());
	if (result.length == 0) {
		str.clear();
		return;
	}
	str.erase(0, result.offset);
	str.erase(result.length);
}

std::string_view StrTrimView(std::string_view str, std::string_view characters_to_trim)
{
	auto result = openttd_rust_bytes_trim(reinterpret_cast<const uint8_t *>(str.data()), str.size(),
		reinterpret_cast<const uint8_t *>(characters_to_trim.data()), characters_to_trim.size());
	return result.length == 0 ? std::string_view{} : str.substr(result.offset, result.length);
}

/**
 * Check whether the given string starts with the given prefix, ignoring case.
 * @param str    The string to look at.
 * @param prefix The prefix to look for.
 * @return True iff the begin of the string is the same as the prefix, ignoring case.
 */
bool StrStartsWithIgnoreCase(std::string_view str, std::string_view prefix)
{
	return openttd_rust_str_starts_with_ignore_case(RustBytes(str), str.size(), RustBytes(prefix), prefix.size(), CHAR_MIN < 0) != 0;
}

/**
 * Check whether the given string ends with the given suffix, ignoring case.
 * @param str    The string to look at.
 * @param suffix The suffix to look for.
 * @return True iff the end of the string is the same as the suffix, ignoring case.
 */
bool StrEndsWithIgnoreCase(std::string_view str, std::string_view suffix)
{
	return openttd_rust_str_ends_with_ignore_case(RustBytes(str), str.size(), RustBytes(suffix), suffix.size(), CHAR_MIN < 0) != 0;
}

/**
 * Compares two string( view)s, while ignoring the case of the characters.
 * @param str1 The first string.
 * @param str2 The second string.
 * @return Less than zero if str1 < str2, zero if str1 == str2, greater than
 *         zero if str1 > str2. All ignoring the case of the characters.
 */
int StrCompareIgnoreCase(std::string_view str1, std::string_view str2)
{
	/* C++ retains its native string_view length policy; Rust scans and maps bytes. Real
	 * suffix views keep every nonempty range valid even though comparing against an empty
	 * view does not read its bytes. */
	int length_order = str1.size() >= str2.size()
		? str1.substr(str2.size()).compare(std::string_view{})
		: std::string_view{}.compare(str2.substr(str1.size()));
	return openttd_rust_str_compare_ignore_case(RustBytes(str1), str1.size(), RustBytes(str2), str2.size(), CHAR_MIN < 0, length_order);
}

/**
 * Compares two string( view)s for equality, while ignoring the case of the characters.
 * @param str1 The first string.
 * @param str2 The second string.
 * @return True iff both strings are equal, barring the case of the characters.
 */
bool StrEqualsIgnoreCase(std::string_view str1, std::string_view str2)
{
	return openttd_rust_str_equals_ignore_case(RustBytes(str1), str1.size(), RustBytes(str2), str2.size(), CHAR_MIN < 0) != 0;
}

/**
 * Checks if a string is contained in another string, while ignoring the case of the characters.
 *
 * @param str The string to search in.
 * @param value The string to search for.
 * @return True if a match was found.
 */
bool StrContainsIgnoreCase(std::string_view str, std::string_view value)
{
	return openttd_rust_str_contains_ignore_case(RustBytes(str), str.size(), RustBytes(value), value.size(), CHAR_MIN < 0) != 0;
}

/**
 * Get the length of an UTF-8 encoded string in number of characters
 * and thus not the number of bytes that the encoded string contains.
 * @param s The string to get the length for.
 * @return The length of the string in characters.
 */
size_t Utf8StringLength(std::string_view str)
{
	Utf8View view(str);
	return std::distance(view.begin(), view.end());
}

bool strtolower(std::string &str, std::string::size_type offs)
{
	return openttd_rust_bytes_lower(reinterpret_cast<uint8_t *>(str.data()), str.size(), offs) != 0;
}

/**
 * Only allow certain keys. You can define the filter to be used. This makes
 *  sure no invalid keys can get into an editbox, like BELL.
 * @param key character to be checked
 * @param afilter the filter to use
 * @return true or false depending if the character is printable/valid or not
 */
bool IsValidChar(char32_t key, CharSetFilter afilter)
{
	return openttd_rust_is_valid_char(key, afilter) != 0;
}

/**
 * Compares two strings using case insensitive natural sort.
 *
 * @param s1 First string to compare.
 * @param s2 Second string to compare.
 * @param ignore_garbage_at_front Skip punctuation characters in the front
 * @return Less than zero if s1 < s2, zero if s1 == s2, greater than zero if s1 > s2.
 */
int StrNaturalCompare(std::string_view s1, std::string_view s2, bool ignore_garbage_at_front)
{
	return openttd_rust_str_natural_compare(RustSpan(s1), RustSpan(s2), ignore_garbage_at_front);
}

/**
 * Checks if a string is contained in another string with a locale-aware comparison that is case sensitive.
 *
 * @param str The string to search in.
 * @param value The string to search for.
 * @return True if a match was found.
 */
[[nodiscard]] bool StrNaturalContains(std::string_view str, std::string_view value)
{
	return openttd_rust_str_natural_contains(RustSpan(str), RustSpan(value)) != 0;
}

/**
 * Checks if a string is contained in another string with a locale-aware comparison that is case insensitive.
 *
 * @param str The string to search in.
 * @param value The string to search for.
 * @return True if a match was found.
 */
[[nodiscard]] bool StrNaturalContainsIgnoreCase(std::string_view str, std::string_view value)
{
	return openttd_rust_str_natural_contains_ignore_case(RustSpan(str), RustSpan(value)) != 0;
}


/**
 * Convert a hex-string to a byte-array, while validating it was actually hex.
 *
 * @param hex The hex-string to convert.
 * @param bytes The byte-array to write the result to.
 *
 * @note The length of the hex-string has to be exactly twice that of the length
 * of the byte-array, otherwise conversion will fail.
 *
 * @return True iff the hex-string was valid and the conversion succeeded.
 */
bool ConvertHexToBytes(std::string_view hex, std::span<uint8_t> bytes)
{
	return openttd_rust_bytes_hex_decode(reinterpret_cast<const uint8_t *>(hex.data()), hex.size(), bytes.data(), bytes.size()) != 0;
}

#ifdef WITH_UNISCRIBE

/* static */ std::unique_ptr<StringIterator> StringIterator::Create()
{
	return std::make_unique<UniscribeStringIterator>();
}

#else

/** The iterator Rust owns, over ICU or without it. */
class RustStringIterator : public StringIterator {
	OpenTTDStringIterator *iterator = openttd_rust_string_iterator_create();

public:
	RustStringIterator() = default;
	RustStringIterator(const RustStringIterator &) = delete;
	RustStringIterator &operator=(const RustStringIterator &) = delete;
	~RustStringIterator() override { openttd_rust_string_iterator_destroy(this->iterator); }

	void SetString(std::string_view s) override { openttd_rust_string_iterator_set_string(this->iterator, RustSpan(s)); }
	size_t SetCurPosition(size_t pos) override { return openttd_rust_string_iterator_set_cur_position(this->iterator, pos); }
	size_t Next(IterType what) override { return openttd_rust_string_iterator_next(this->iterator, what); }
	size_t Prev(IterType what) override { return openttd_rust_string_iterator_prev(this->iterator, what); }
};

#if defined(WITH_COCOA) && !defined(SETTINGSGEN)
/* static */ std::unique_ptr<StringIterator> StringIterator::Create()
{
	std::unique_ptr<StringIterator> i = OSXStringIterator::Create();
	if (i != nullptr) return i;

	return std::make_unique<RustStringIterator>();
}
#else
/* static */ std::unique_ptr<StringIterator> StringIterator::Create()
{
	return std::make_unique<RustStringIterator>();
}
#endif /* defined(WITH_COCOA) && !defined(SETTINGSGEN) */

#endif

/**
 * Get the environment variable using std::getenv and when it is an empty string (or nullptr), return \c std::nullopt instead.
 * @param variable The environment variable to read from.
 * @return The environment value, or \c std::nullopt.
 */
std::optional<std::string_view> GetEnv(const char *variable)
{
	auto val = std::getenv(variable);
	if (val == nullptr || *val == '\0') return std::nullopt;
	return val;
}
