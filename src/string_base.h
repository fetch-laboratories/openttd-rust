/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

#ifndef STRING_BASE_H
#define STRING_BASE_H

#include "rust/byte_span_ffi.h"
#include "rust/string_services.h"
#include "string_type.h"

/** A text cursor, which only Rust reads. */
struct OpenTTDStringIterator;
extern "C" {
OpenTTDStringIterator *openttd_rust_string_iterator_create();
void openttd_rust_string_iterator_destroy(OpenTTDStringIterator *iterator);
size_t openttd_rust_string_iterator_next(OpenTTDStringIterator *iterator, uint8_t what);
size_t openttd_rust_string_iterator_prev(OpenTTDStringIterator *iterator, uint8_t what);
size_t openttd_rust_string_iterator_set_cur_position(OpenTTDStringIterator *iterator, size_t pos);
void openttd_rust_string_iterator_set_string(OpenTTDStringIterator *iterator, OpenTTDByteSpan s);
}

/** Class for iterating over different kind of parts of a string. Rust owns the iterator (`string_base.rs`) and uses it itself: this face is for a console adapter (`strings-console.cpp`). */
class StringIterator {
	OpenTTDStringIterator *iterator;

	StringIterator() : iterator(openttd_rust_string_iterator_create()) {}

public:
	/** Type of the iterator. */
	enum IterType : uint8_t {
		ITER_CHARACTER, ///< Iterate over characters (or more exactly grapheme clusters).
		ITER_WORD,      ///< Iterate over words.
	};

	/** Sentinel to indicate end-of-iteration. */
	static const size_t END = SIZE_MAX;

	/**
	 * Create a new iterator instance.
	 * @return New iterator instance.
	 */
	static std::unique_ptr<StringIterator> Create() { return std::unique_ptr<StringIterator>(new StringIterator()); }

	StringIterator(const StringIterator &) = delete;
	StringIterator &operator=(const StringIterator &) = delete;
	~StringIterator() { openttd_rust_string_iterator_destroy(this->iterator); }

	/**
	 * Set a new iteration string. Must also be called if the string contents
	 * changed. The cursor is reset to the start of the string.
	 * @param s New string.
	 */
	void SetString(std::string_view s) { openttd_rust_string_iterator_set_string(this->iterator, RustByteSpan(s)); }

	/**
	 * Change the current string cursor.
	 * @param pos New cursor position.
	 * @return Actual new cursor position at the next valid character boundary.
	 * @pre pos has to be inside the current string.
	 */
	size_t SetCurPosition(size_t pos) { return openttd_rust_string_iterator_set_cur_position(this->iterator, pos); }

	/**
	 * Advance the cursor by one iteration unit.
	 * @return New cursor position (in bytes) or #END if the cursor is already at the end of the string.
	 */
	size_t Next(IterType what = ITER_CHARACTER) { return openttd_rust_string_iterator_next(this->iterator, what); }

	/**
	 * Move the cursor back by one iteration unit.
	 * @return New cursor position (in bytes) or #END if the cursor is already at the start of the string.
	 */
	size_t Prev(IterType what = ITER_CHARACTER) { return openttd_rust_string_iterator_prev(this->iterator, what); }
};

#endif /* STRING_BASE_H */
