/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file strings_ffi.h String formatting, which Rust owns (`strings.rs`). Each `result` is a `std::string` that takes the text at its end; no entry keeps a pointer. */
#ifndef RUST_STRINGS_FFI_H
#define RUST_STRINGS_FFI_H
#include "byte_span_ffi.h"
#include "encoded_ffi.h"
#include "../cargo_type.h"
#include "../vehicle_type.h"
struct GRFFile;
struct Town;
struct TownNameParams;
extern "C" {
uint8_t openttd_rust_build_cargo_acceptance_string(const CargoArray &acceptance, uint32_t label, std::string *result);
uint32_t openttd_rust_convert_display_speed_to_kmhish_speed(uint32_t speed, VehicleType type);
uint32_t openttd_rust_convert_display_speed_to_speed(uint32_t speed, VehicleType type);
uint32_t openttd_rust_convert_kmhish_speed_to_display_speed(uint32_t speed, VehicleType type);
uint32_t openttd_rust_convert_speed_to_display_speed(uint32_t speed, VehicleType type);
void openttd_rust_get_grf_string_with_text_stack(const GRFFile *grffile, uint32_t grfstringid, const int32_t *textstack, size_t count, std::string *result);
/** The text of a string, until the strings are next replaced. */
OpenTTDByteSpan openttd_rust_get_string_ptr(uint32_t string);
/** `params` is aligned for its type. Each parameter gets the type that the string gives it. */
void openttd_rust_get_string_with_args(uint32_t string, OpenTTDRustEncodedParameter *params, size_t count, std::string *result);
void openttd_rust_get_town_name(const Town *t, std::string *result);
void openttd_rust_get_town_name_with_params(const TownNameParams *par, uint32_t townnameparts, std::string *result);
}
#endif /* RUST_STRINGS_FFI_H */
