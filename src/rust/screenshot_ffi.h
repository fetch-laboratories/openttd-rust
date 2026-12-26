/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file screenshot_ffi.h What C++ calls of the screenshots (`screenshot.rs`). */
#ifndef RUST_SCREENSHOT_FFI_H
#define RUST_SCREENSHOT_FFI_H
#include "services_ffi.h"
extern "C" {
OpenTTDByteSpan openttd_rust_full_screenshot_path();
uint8_t openttd_rust_make_screenshot(uint8_t t, OpenTTDByteSpan name, uint32_t width, uint32_t height);
void openttd_rust_make_screenshot_with_confirm(uint8_t t);
void openttd_rust_real_make_screenshot(uint8_t t, OpenTTDByteSpan name, uint32_t width, uint32_t height);
void openttd_rust_screenshot_confirmation(uint8_t confirmed);
}
#endif /* RUST_SCREENSHOT_FFI_H */
