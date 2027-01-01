/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town_founding_ffi.h Synchronous founding policy boundary. */
#ifndef RUST_TOWN_FOUNDING_FFI_H
#define RUST_TOWN_FOUNDING_FFI_H
#include "service_defaults.hpp"
#include "command_services_ffi.h"
#include "town_name_ffi.h"
#include "../clear_map.h"
#include "../tree_map.h"
#include "../cargotype.h"
#include "../command_type.h"
struct OpenTTDRoadCommandContext;
struct OpenTTDTownCommandServices;
/** All services are direct noexcept calls. World reentry may mutate any owner;
 * Rust retains no owner borrow across it. */
/** Strong native IDs cross only as their documented wire representations:
 * TileIndex uint32_t, TownID uint16_t, CompanyID uint8_t. Native wrappers
 * explicitly construct IDs and expose .base(); enums retain their native type. */
/** Defined in the generated table header, which only the C++ that fills it includes. */
struct OpenTTDTownFoundingServices;
const OpenTTDTownFoundingServices &GetRustTownFoundingServices() noexcept;
extern "C" {
uint openttd_rust_town_default_number(const OpenTTDTownFoundingServices *);
uint8_t openttd_rust_town_generate_abi(const OpenTTDTownFoundingServices *, const OpenTTDRoadCommandContext *, TownLayout, bool, uint);
extern "C++" inline bool openttd_rust_town_generate(const OpenTTDTownFoundingServices *a0, const OpenTTDRoadCommandContext *a1, TownLayout a2, bool a3, uint a4) { return openttd_rust_town_generate_abi(a0, a1, a2, a3, a4) != 0; }
}
#endif /* RUST_TOWN_FOUNDING_FFI_H */
