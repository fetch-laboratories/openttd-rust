/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file stringfilter_type.h Searching and filtering using a stringterm. */

#ifndef STRINGFILTER_TYPE_H
#define STRINGFILTER_TYPE_H

#include "strings_type.h"
#include "rust/owned_bytes.h"
#include "rust/string_services.h"

#include "abi-record-stringfilter.h"

/* stringfilter_type.rs parses the term and matches the lines. */
extern "C" {
void openttd_rust_string_filter_add_line(OpenTTDStringFilter &filter, OpenTTDByteSpan str);
void openttd_rust_string_filter_destroy(OpenTTDStringFilter &filter);
void openttd_rust_string_filter_reset_state(OpenTTDStringFilter &filter);
void openttd_rust_string_filter_set_filter_term(OpenTTDStringFilter &filter, OpenTTDByteSpan str);
}

/**
 * String filter and state.
 *
 * The filter takes a stringterm and parses it into words separated by whitespace.
 * The whitespace-separation can be avoided by quoting words in the searchterm using " or '.
 * The quotation characters can be nested or concatenated in a unix-shell style.
 *
 * When filtering an item, all words are checked for matches, and the filter matches if every word
 * matched. So, effectively this is a AND search for all entered words.
 *
 * Once the filter is set up using SetFilterTerm, multiple items can be filtered consecutively.
 *  1. For every item first call ResetState() which resets the matching-state.
 *  2. Pass all lines of the item via AddLine() to the filter.
 *  3. Check the matching-result for the item via GetState().
 */
struct StringFilter : private OpenTTDStringFilter {
public:
	/**
	 * Constructor for filter.
	 * @param case_sensitive Pointer to a (usually static) variable controlling the case-sensitivity. nullptr means always case-insensitive.
	 */
	StringFilter(const bool *case_sensitive = nullptr, bool locale_aware = true) : OpenTTDStringFilter{{}, 0, case_sensitive, locale_aware} {}
	StringFilter(StringFilter &&other) : OpenTTDStringFilter(other) { other.word_index = {}; }
	StringFilter &operator=(StringFilter &&other) { std::swap<OpenTTDStringFilter>(*this, other); return *this; }
	~StringFilter() { openttd_rust_string_filter_destroy(*this); }

	/**
	 * Set the term to filter on.
	 * @param str Filter term
	 */
	void SetFilterTerm(std::string_view str) { openttd_rust_string_filter_set_filter_term(*this, RustByteSpan(str)); }

	/**
	 * Check whether any filter words were entered.
	 * @return true if no words were entered.
	 */
	bool IsEmpty() const { return this->word_index.empty(); }

	/** The record, which a badge text filter reads and changes. */
	OpenTTDStringFilter &Record() { return *this; }

	/** Reset the matching state to process a new item. */
	void ResetState() { openttd_rust_string_filter_reset_state(*this); }
	void AddLine(const char *) = delete; // prevent implicit construction of string_view from potential nullptr
	/**
	 * Pass another text line from the current item to the filter.
	 *
	 * You can call this multiple times for a single item, if the filter shall apply to multiple things.
	 * Before processing the next item you have to call ResetState().
	 *
	 * @param str Another line from the item.
	 */
	void AddLine(std::string_view str) { openttd_rust_string_filter_add_line(*this, RustByteSpan(str)); }

	/**
	 * Get the matching state of the current item.
	 * @return true if matched.
	 */
	bool GetState() const { return this->word_matches == this->word_index.size(); }
};

#endif /* STRINGFILTER_TYPE_H */
