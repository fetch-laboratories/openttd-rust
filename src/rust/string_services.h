/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file string_services.h Shared native string storage operations. */
#ifndef RUST_STRING_SERVICES_H
#define RUST_STRING_SERVICES_H
#include <string>
#include <string_view>
#include "byte_span_ffi.h"
/** Receives the bytes of a string during the call that produced it. */
using OpenTTDRustStringSink = void (*)(void *target, const uint8_t *bytes, size_t length) noexcept;
/** The bytes of a text, for a call that keeps none of them. */
inline OpenTTDByteSpan RustByteSpan(std::string_view text) { return {reinterpret_cast<const uint8_t *>(text.data()), text.size()}; }
/** The text of the bytes that Rust lends. */
inline std::string_view RustByteSpanView(OpenTTDByteSpan span) { return {reinterpret_cast<const char *>(span.data), span.size}; }
inline void RustStringAppend(void *text, const uint8_t *data, size_t size) noexcept
{
	static_cast<std::string *>(text)->append(reinterpret_cast<const char *>(data), size);
}
extern "C" void openttd_rust_string_append_bind(void (*append)(void *, const uint8_t *, size_t) noexcept);
#endif /* RUST_STRING_SERVICES_H */
