/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file highscore_ffi.h The highscore table and its file, which Rust owns (highscore.rs). */
#ifndef RUST_HIGHSCORE_FFI_H
#define RUST_HIGHSCORE_FFI_H
#include "byte_span_ffi.h"
#include "abi-record-highscore.h"
struct OpenTTDCompanyRecord;
struct OpenTTDSharedServices;
extern "C" {
OpenTTDHighScore openttd_rust_highscore_get(size_t difficulty, size_t rank);
uint32_t openttd_rust_highscore_performance_title(uint32_t value);
int8_t openttd_rust_highscore_save_value(const OpenTTDCompanyRecord *c);
int8_t openttd_rust_highscore_save_value_network(const OpenTTDSharedServices *shared);
}
#endif /* RUST_HIGHSCORE_FFI_H */
