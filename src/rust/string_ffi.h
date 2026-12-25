/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file string_ffi.h Natural order, character filter and text cursor, which Rust owns (`string_func.rs`, `string_base.rs`). No entry keeps a span. */
#ifndef RUST_STRING_FFI_H
#define RUST_STRING_FFI_H
#include "../string_base.h"
#include "byte_span_ffi.h"
/** A text cursor, which only Rust reads. */
struct OpenTTDStringIterator;
extern "C" {
uint8_t openttd_rust_is_valid_char(uint32_t key, CharSetFilter afilter);
int32_t openttd_rust_str_natural_compare(OpenTTDByteSpan s1, OpenTTDByteSpan s2, bool ignore_garbage_at_front);
uint8_t openttd_rust_str_natural_contains(OpenTTDByteSpan str, OpenTTDByteSpan value);
uint8_t openttd_rust_str_natural_contains_ignore_case(OpenTTDByteSpan str, OpenTTDByteSpan value);
OpenTTDStringIterator *openttd_rust_string_iterator_create();
void openttd_rust_string_iterator_destroy(OpenTTDStringIterator *iterator);
size_t openttd_rust_string_iterator_next(OpenTTDStringIterator *iterator, StringIterator::IterType what);
size_t openttd_rust_string_iterator_prev(OpenTTDStringIterator *iterator, StringIterator::IterType what);
size_t openttd_rust_string_iterator_set_cur_position(OpenTTDStringIterator *iterator, size_t pos);
void openttd_rust_string_iterator_set_string(OpenTTDStringIterator *iterator, OpenTTDByteSpan s);
}
#endif /* RUST_STRING_FFI_H */
