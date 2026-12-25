/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file string_sink_ffi.h The callback that takes a string from the language that made it. */
#ifndef RUST_STRING_SINK_FFI_H
#define RUST_STRING_SINK_FFI_H
#include <cstddef>
#include <cstdint>
/** Receives the bytes of a string during the call that produced it. */
using OpenTTDRustStringSink = void (*)(void *target, const uint8_t *bytes, size_t length) noexcept;
#endif /* RUST_STRING_SINK_FFI_H */
