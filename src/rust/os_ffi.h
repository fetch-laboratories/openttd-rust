/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file os_ffi.h System calls, which Rust owns (`openttd.rs`, `win32.rs`). No entry keeps a span. */
#ifndef RUST_OS_FFI_H
#define RUST_OS_FFI_H
#include "byte_span_ffi.h"
#include "string_sink_ffi.h"
extern "C" {
void openttd_rust_os_open_browser(OpenTTDByteSpan url);
void openttd_rust_show_info(OpenTTDByteSpan str);
void openttd_rust_show_os_error_box(OpenTTDByteSpan buf);

/* Only on Windows. */
void openttd_rust_create_console();
uint8_t openttd_rust_get_clipboard_contents(OpenTTDRustStringSink sink, void *target);
uint8_t openttd_rust_my_show_cursor(bool show, bool toggle);
}
#endif /* RUST_OS_FFI_H */
