/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file snow_line_ffi.h The snow line's exports and the leaf that deletes a loaded table. */
#ifndef RUST_SNOW_LINE_FFI_H
#define RUST_SNOW_LINE_FFI_H
#include "service_defaults.hpp"
struct SnowLine;
struct OpenTTDSnowLineSupport {
	SnowLine *(*create)() noexcept OPENTTD_SERVICE_DEFAULT(create);
	void (*destroy)(SnowLine *) noexcept OPENTTD_SERVICE_DEFAULT(destroy);
};
struct OpenTTDSharedServices;
extern "C" {
uint8_t openttd_rust_snow_line_is_set_abi();
extern "C++" inline bool openttd_rust_snow_line_is_set() { return openttd_rust_snow_line_is_set_abi() != 0; }
void openttd_rust_snow_line_set(const OpenTTDSnowLineSupport *, SnowLine *);
void openttd_rust_snow_line_clear(const OpenTTDSharedServices *);
uint8_t openttd_rust_snow_line_get(const OpenTTDSharedServices *);
uint8_t openttd_rust_snow_line_lowest(const OpenTTDSharedServices *);
}
#endif
