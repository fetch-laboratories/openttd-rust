/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file house_ffi.h Typed native services for the Rust house lifecycle owner. */
#ifndef RUST_HOUSE_FFI_H
#define RUST_HOUSE_FFI_H
struct GRFFile;
#include "town_ffi.h"
#include <cstddef>
#include <cstdint>
/* Lean header: the standalone town protocol fixture includes it without game headers. */
struct HouseSpec;
struct Town;
struct Station;
using OpenTTDStation = Station;
struct OpenTTDCommandServices;

/** Narrow observations, acquired only at the phase that uses these fields. */
struct OpenTTDHouseLoopTile { uint8_t age; bool completed, lift_has_destination; };
struct OpenTTDHouseLift { uint8_t position, destination; bool has_destination; };
struct OpenTTDHouseConstruction { uint16_t house; uint8_t tick; bool completed; };
struct OpenTTDHouseCache { uint16_t house, town; bool completed; };
struct OpenTTDHouseAge { uint8_t age; bool completed; };
struct OpenTTDHouseEntry { OpenTTDTownRef town; uint16_t house; };
struct OpenTTDHouseLoopSpec { uint16_t callbacks; uint8_t flags, population, mail, minimum_life; };
struct OpenTTDHouseAnimationSpec { uint16_t callbacks; uint8_t extra_flags; };
struct OpenTTDHouseNewSpec { uint16_t callbacks; uint8_t flags, processing_time; };
struct OpenTTDHouseProduction { uint16_t callbacks; uint8_t population, mail; };
struct OpenTTDHouseRemoval { uint8_t factor; uint16_t rating; };
struct OpenTTDHouseAcceptance { uint8_t accepts[16], amounts[16]; };
struct OpenTTDHouseServices;
/* Resolver and AnimationBase services live beside their native templates. */

extern "C" {
void openttd_rust_animate_house(uint32_t);
void openttd_rust_house_accepted_tile(const OpenTTDTownLeaves *, const OpenTTDSharedServices *, uint32_t, uint32_t *, uint64_t *);
void openttd_rust_house_accepted_prototype(const OpenTTDTownLeaves *, const OpenTTDSharedServices *, uint16_t, uint32_t *);
void openttd_rust_house_place(const OpenTTDTownLeaves *, const OpenTTDSharedServices *, OpenTTDCommandCost *, uint16_t flags, uint32_t tile, uint16_t house, bool is_protected, bool replace);
void openttd_rust_house_produced(const OpenTTDTownLeaves *, const OpenTTDSharedServices *, uint32_t tile, uint32_t *produced);
void openttd_rust_house_rebuild_caches(const OpenTTDTownLeaves *, const OpenTTDSharedServices *);
void openttd_rust_house_update_all(const OpenTTDTownLeaves *, const OpenTTDSharedServices *);
}
#endif /* RUST_HOUSE_FFI_H */
