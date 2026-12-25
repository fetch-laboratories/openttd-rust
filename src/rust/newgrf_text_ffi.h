/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_text_ffi.h GRF text table and language selection, which Rust owns (`newgrf_text.rs`). */
#ifndef RUST_NEWGRF_TEXT_FFI_H
#define RUST_NEWGRF_TEXT_FFI_H
#include "byte_span_ffi.h"
#include "../newgrf_text_type.h"
struct OpenTTDSharedServices;
extern "C" {
void openttd_rust_grf_text_translate(uint32_t, uint8_t, bool, const uint8_t *, size_t, uint32_t, void *, void (*)(void *, const uint8_t *, size_t) noexcept);
uint32_t openttd_rust_grf_text_id(uint32_t, uint32_t);
uint32_t openttd_rust_grf_text_map(uint32_t, uint32_t);
OpenTTDByteSpan openttd_rust_grf_text_get(const OpenTTDSharedServices *, size_t, uint32_t *);
void openttd_rust_grf_text_set_language(uint8_t);
uint8_t openttd_rust_grf_text_check_language_abi(uint8_t, uint8_t);
extern "C++" inline bool openttd_rust_grf_text_check_language(uint8_t a0, uint8_t a1) { return openttd_rust_grf_text_check_language_abi(a0, a1) != 0; }
}
#endif
