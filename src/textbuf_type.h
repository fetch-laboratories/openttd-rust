/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file textbuf_type.h Stuff related to text buffers, which are Rust's (`textbuf_type.rs`). */

#ifndef TEXTBUF_TYPE_H
#define TEXTBUF_TYPE_H

#include "string_type.h"
#include "strings_type.h"
#include "rust/call_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/string_services.h"
#include "abi-record-textbuf.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_textbuf_assign(OpenTTDTextbuf *textbuf, OpenTTDByteSpan text);
void OPENTTD_RUST_CALL openttd_rust_textbuf_delete_all(OpenTTDTextbuf *textbuf);
}

/** Helper/buffer for input fields, which is a member of a QueryString. */
struct Textbuf : OpenTTDTextbuf {
	void Assign(std::string_view text) { openttd_rust_textbuf_assign(this, RustByteSpan(text)); }
	void DeleteAll() { openttd_rust_textbuf_delete_all(this); }
	std::string_view GetText() const { return this->buf; }
};
static_assert(sizeof(Textbuf) == sizeof(OpenTTDTextbuf));

#endif /* TEXTBUF_TYPE_H */
