/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file language_ffi.h The language list and the loaded pack, which Rust owns (`language.rs`). No entry keeps a span. */
#ifndef RUST_LANGUAGE_FFI_H
#define RUST_LANGUAGE_FFI_H
#include "../language.h"
#include "byte_span_ffi.h"
extern "C" {
const LanguageMetadata *openttd_rust_choose_language(OpenTTDByteSpan config_language_file, OpenTTDByteSpan locale);
#if !(defined(_WIN32) || defined(__APPLE__))
uint8_t openttd_rust_get_current_locale(const char *param, void (*sink)(void *target, const uint8_t *bytes, size_t length) noexcept, void *target);
#endif
const LanguageMetadata *openttd_rust_get_language(uint8_t newgrflangid);
uint8_t openttd_rust_language_is_reasonably_finished(const LanguagePackHeader &header);
uint8_t openttd_rust_read_language_pack(const LanguageMetadata &lang);
}
#endif /* RUST_LANGUAGE_FFI_H */
