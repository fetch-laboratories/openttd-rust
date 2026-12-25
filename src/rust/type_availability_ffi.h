/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file type_availability_ffi.h Paired introduction and construction availability. */
#ifndef RUST_TYPE_AVAILABILITY_FFI_H
#define RUST_TYPE_AVAILABILITY_FFI_H
#include "engine_ffi.h"
#include "../rail_type.h"
#include "../road_type.h"
#include "../newgrf_badge_type.h"
#include "abi-record-probe.h"
struct Company;
struct OpenTTDCompanyIdentityServices;
struct OpenTTDEngineCapabilitiesServices;
/* These leaves neither reset pools nor yield. Engine lifecycle scalar reads end before every callback.
 * Panics and environmental exceptions abort; ordinary play has no throwing leaf. */
#include "abi-table-type_availability.h"
const OpenTTDTypeAvailabilityServices &GetRustTypeAvailabilityServices() noexcept;
extern "C" {
/* Pinned Rust 1.99 can return noncanonical bool bytes for the four Has/Val bit predicates.
 * Their wire results are uint8_t 0/1; logical APIs and callbacks remain bool. */
uint8_t openttd_rust_has_rail_type(const OpenTTDTypeAvailabilityServices *, uint8_t, RailType);
uint8_t openttd_rust_val_rail_type(const OpenTTDSharedServices *, RailType);
uint64_t openttd_rust_company_rail_types( const OpenTTDTypeAvailabilityServices *, uint8_t, bool);
uint64_t openttd_rust_rail_types( const OpenTTDTypeAvailabilityServices *, bool);
uint8_t openttd_rust_val_road_type(const OpenTTDSharedServices *, RoadType);
uint64_t openttd_rust_add_date_road_types(uint64_t, int32_t);
uint64_t openttd_rust_company_road_types( const OpenTTDTypeAvailabilityServices *, uint8_t, bool);
uint64_t openttd_rust_road_types( const OpenTTDTypeAvailabilityServices *, bool);
}
#endif
