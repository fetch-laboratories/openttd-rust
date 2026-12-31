/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file querystring_gui.h Base for the GUIs that have an edit box in them. */

#ifndef QUERYSTRING_GUI_H
#define QUERYSTRING_GUI_H

#include "textbuf_type.h"
#include "textbuf_gui.h"
#include "window_gui.h"
#include "abi-record-querystring_gui.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_query_string_drop(OpenTTDQueryString *query);
void OPENTTD_RUST_CALL openttd_rust_query_string_new(OpenTTDQueryString *query, uint16_t size, uint16_t chars);
void OPENTTD_RUST_CALL openttd_rust_update_osk_original_text(const OpenTTDWindow *parent, WidgetID button);
}

/**
 * Data stored about a string that can be modified in the GUI. Rust (`querystring_gui.rs`) makes, uses and frees the record, and has its address for that of the whole.
 */
struct QueryString : OpenTTDQueryString {
	/* Special actions when hitting ENTER or ESC. (only keyboard, not OSK) */
	static const int ACTION_NOTHING  = -1; ///< Nothing.
	static const int ACTION_DESELECT = -2; ///< Deselect editbox.
	static const int ACTION_CLEAR    = -3; ///< Clear editbox.

	/**
	 * Initialize string.
	 * @param size Maximum size in bytes.
	 * @param chars Maximum size in chars.
	 */
	QueryString(uint16_t size, uint16_t chars = UINT16_MAX) { openttd_rust_query_string_new(this, size, chars); }
	QueryString(const QueryString &) = delete;
	QueryString &operator=(const QueryString &) = delete;
	~QueryString() { openttd_rust_query_string_drop(this); }
};

/** The face of `osk_gui.rs`. */
inline void UpdateOSKOriginalText(const Window *parent, WidgetID button) { openttd_rust_update_osk_original_text(parent, button); }

#endif /* QUERYSTRING_GUI_H */
