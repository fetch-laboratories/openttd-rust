/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file string_ffi.h Natural order and character filter, which Rust owns (`string_func.rs`). No entry keeps a span. */
#ifndef RUST_STRING_FFI_H
#define RUST_STRING_FFI_H
#include "../string_type.h"
#include "byte_span_ffi.h"
extern "C" {
uint8_t openttd_rust_is_valid_char(uint32_t key, CharSetFilter afilter);
int32_t openttd_rust_str_natural_compare(OpenTTDByteSpan s1, OpenTTDByteSpan s2, bool ignore_garbage_at_front);
uint8_t openttd_rust_str_natural_contains(OpenTTDByteSpan str, OpenTTDByteSpan value);
uint8_t openttd_rust_str_natural_contains_ignore_case(OpenTTDByteSpan str, OpenTTDByteSpan value);
}
#endif /* RUST_STRING_FFI_H */
