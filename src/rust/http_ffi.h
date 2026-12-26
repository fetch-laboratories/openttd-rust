/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file http_ffi.h Rust HTTP clients and the table of their C++ callback. */
#ifndef RUST_HTTP_FFI_H
#define RUST_HTTP_FFI_H
#include "byte_span_ffi.h"
struct HTTPCallback;
/** Defined in the generated table header, which only the C++ that fills or calls it includes. */
struct OpenTTDHttpCallbackServices;
const OpenTTDHttpCallbackServices &GetRustHttpCallbackServices() noexcept;
extern "C" {
void openttd_rust_http_connect(const OpenTTDHttpCallbackServices *, OpenTTDByteSpan uri, HTTPCallback *, OpenTTDByteSpan data) noexcept;
void openttd_rust_http_initialize(OpenTTDByteSpan revision) noexcept;
void openttd_rust_http_receive() noexcept;
void openttd_rust_http_uninitialize() noexcept;
}
#endif /* RUST_HTTP_FFI_H */
