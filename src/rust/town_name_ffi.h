/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town_name_ffi.h Town name policy and borrowed rendering frames. */
#ifndef RUST_TOWN_NAME_FFI_H
#define RUST_TOWN_NAME_FFI_H
#include "service_defaults.hpp"
#include <string>
#include <set>
#include "town_ffi.h"
#include "services_ffi.h"
#include "byte_span_ffi.h"
#include "../townname_type.h"
struct Randomizer;
struct OpenTTDTownNames;
extern "C" {
uint8_t openttd_rust_town_verify_name_abi(const OpenTTDSharedServices *, uint32_t, const TownNameParams *, OpenTTDTownNames *);
extern "C++" inline bool openttd_rust_town_verify_name(const OpenTTDSharedServices *a0, uint32_t a1, const TownNameParams *a2, OpenTTDTownNames *a3) { return openttd_rust_town_verify_name_abi(a0, a1, a2, a3) != 0; }
uint8_t openttd_rust_town_generate_name_abi(const OpenTTDSharedServices *, Randomizer *, uint32_t *, const TownNameParams *, OpenTTDTownNames *);
extern "C++" inline bool openttd_rust_town_generate_name(const OpenTTDSharedServices *a0, Randomizer *a1, uint32_t *a2, const TownNameParams *a3, OpenTTDTownNames *a4) { return openttd_rust_town_generate_name_abi(a0, a1, a2, a3, a4) != 0; }
OpenTTDTownNames *openttd_rust_town_names_new();
void openttd_rust_town_names_destroy(OpenTTDTownNames *);
void openttd_rust_town_names_insert(OpenTTDTownNames *, OpenTTDByteSpan);
void openttd_rust_town_names_clear(OpenTTDTownNames *);
}
#endif /* RUST_TOWN_NAME_FFI_H */
