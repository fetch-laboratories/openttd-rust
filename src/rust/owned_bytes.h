/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file owned_bytes.h Inline views and assignment of Rust-owned string bytes. */
#ifndef RUST_OWNED_BYTES_H
#define RUST_OWNED_BYTES_H
#include "call_ffi.h"
#include "byte_span_ffi.h"
#include "rust_vector.h"
#include <string>
#include <string_view>
class EncodedString;
inline std::string_view RustBytesView(const RustVector<uint8_t> &bytes) { return bytes.empty() ? std::string_view{} : std::string_view{reinterpret_cast<const char *>(bytes.items), bytes.count}; }
inline std::string_view RustBytesView(OpenTTDByteSpan bytes) { return {reinterpret_cast<const char *>(bytes.data), bytes.size}; }
extern "C" void OPENTTD_RUST_CALL openttd_rust_owned_bytes_assign(RustVector<uint8_t> *, OpenTTDByteSpan);
inline void RustBytesAssign(RustVector<uint8_t> &bytes, std::string_view text) { openttd_rust_owned_bytes_assign(&bytes, {reinterpret_cast<const uint8_t *>(text.data()), text.size()}); }
/** An EncodedString member of a Rust record: its encoded bytes, which Rust assigns and frees. */
struct RustEncodedText : RustVector<uint8_t> {
	std::string GetDecodedString() const;
	operator EncodedString() const;
};
static_assert(sizeof(RustEncodedText) == sizeof(RustVector<uint8_t>));
#endif /* RUST_OWNED_BYTES_H */
