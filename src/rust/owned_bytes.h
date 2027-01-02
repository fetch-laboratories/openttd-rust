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
extern "C" void OPENTTD_RUST_CALL openttd_rust_owned_bytes_assign(RustVector<uint8_t> *, OpenTTDByteSpan);
extern "C" void OPENTTD_RUST_CALL openttd_rust_owned_bytes_drop(RustVector<uint8_t> *);
inline void RustBytesAssign(RustVector<uint8_t> &bytes, std::string_view text) { openttd_rust_owned_bytes_assign(&bytes, {reinterpret_cast<const uint8_t *>(text.data()), text.size()}); }
/** A std::string member of a Rust record: its bytes, which Rust assigns and frees. */
struct RustText : RustVector<uint8_t> {
	operator std::string_view() const { return RustBytesView(*this); }
	RustText &operator=(std::string_view text) { RustBytesAssign(*this, text); return *this; }
};
static_assert(sizeof(RustText) == sizeof(RustVector<uint8_t>));
/** An EncodedString member of a Rust record: its encoded bytes, which Rust assigns and frees. */
struct RustEncodedText : RustVector<uint8_t> {
	operator EncodedString() const;
};
static_assert(sizeof(RustEncodedText) == sizeof(RustVector<uint8_t>));
#endif /* RUST_OWNED_BYTES_H */
