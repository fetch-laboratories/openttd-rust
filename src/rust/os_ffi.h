/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file os_ffi.h System calls, which Rust owns (`win32.rs`). */
#ifndef RUST_OS_FFI_H
#define RUST_OS_FFI_H
#include <stdint.h>
extern "C" {
/* Only on Windows. */
void openttd_rust_create_console();
uint8_t openttd_rust_my_show_cursor(bool show, bool toggle);
}
#endif /* RUST_OS_FFI_H */
