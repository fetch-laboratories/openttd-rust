/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file snow_line_ffi.h The snow line's exports. */
#ifndef RUST_SNOW_LINE_FFI_H
#define RUST_SNOW_LINE_FFI_H
#include <cstdint>
extern "C" {
uint8_t openttd_rust_snow_line_is_set_abi();
extern "C++" inline bool openttd_rust_snow_line_is_set() { return openttd_rust_snow_line_is_set_abi() != 0; }
uint8_t openttd_rust_snow_line_get();
uint8_t openttd_rust_snow_line_lowest();
}
#endif
