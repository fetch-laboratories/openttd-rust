/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file textbuf_gui.h Stuff related to the text buffer GUI. */

#ifndef TEXTBUF_GUI_H
#define TEXTBUF_GUI_H

#include "window_gui.h"
#include "string_type.h"
#include "strings_type.h"
#include "rust/call_ffi.h"
#include "rust/string_services.h"

/** Flags used in ShowQueryString() call */
enum class QueryStringFlag : uint8_t {
	AcceptUnchanged, ///< return success even when the text didn't change
	EnableDefault, ///< enable the 'Default' button ("\0" is returned)
	LengthIsInChars, ///< the length of the string is counted in characters
	EnableMove, ///< enable the 'Move' button
};

using QueryStringFlags = EnumBitSet<QueryStringFlag, uint8_t>;

/** Callback procedure for the ShowQuery method. */
typedef void QueryCallbackProc(Window*, bool);

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_show_query(OpenTTDByteSpan caption, OpenTTDByteSpan message, OpenTTDWindow *parent, void *callback, bool focus);
void OPENTTD_RUST_CALL openttd_rust_show_query_string(OpenTTDByteSpan str, StringID caption, uint32_t maxsize, OpenTTDWindow *parent, uint8_t afilter, uint8_t flags);
}

/* The faces of `misc_gui.rs`. */
inline void ShowQueryString(std::string_view str, StringID caption, uint max_len, Window *parent, CharSetFilter afilter, QueryStringFlags flags) { openttd_rust_show_query_string(RustByteSpan(str), caption, max_len, parent, afilter, flags.base()); }
inline void ShowQuery(EncodedString &&caption, EncodedString &&message, Window *w, QueryCallbackProc *callback, bool focus = false)
{
	openttd_rust_show_query(RustByteSpan(RustEncodedBytes(caption)), RustByteSpan(RustEncodedBytes(message)), w, reinterpret_cast<void *>(callback), focus);
}

#endif /* TEXTBUF_GUI_H */
