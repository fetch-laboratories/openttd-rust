/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file type_availability_ffi.h Paired introduction and construction availability. */
#ifndef RUST_TYPE_AVAILABILITY_FFI_H
#define RUST_TYPE_AVAILABILITY_FFI_H
#include "engine_ffi.h"
#include "../rail_type.h"
#include "../road_type.h"
#include "../newgrf_badge_type.h"
#include "abi-record-probe.h"
class RoadTypeInfo;
struct Company;
struct OpenTTDCompanyIdentityServices;
struct OpenTTDEngineCapabilitiesServices;
/* Native TypeInfo storage supplies immutable metadata. These leaves neither reset
 * pools nor yield. Engine lifecycle scalar reads end before every callback.
 * Panics and environmental exceptions abort; ordinary play has no throwing leaf. */
struct OpenTTDTypeAvailabilityServices {
	uint64_t (*avail_railtypes)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(avail_railtypes);
	uint64_t (*avail_roadtypes)(Company *) noexcept OPENTTD_SERVICE_DEFAULT(avail_roadtypes);
	const OpenTTDEngineCapabilitiesServices *capabilities;
	const OpenTTDEnvironmentServices *environment;
	const OpenTTDCompanyIdentityServices *identity;
	OpenTTDBadgeSpan (*road_badges)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_badges);
	uint16_t (*road_cost_multiplier)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_cost_multiplier);
	uint8_t (*road_flags)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_flags);
	const RoadTypeInfo *(*road_info)(RoadType) noexcept OPENTTD_SERVICE_DEFAULT(road_info);
	uint64_t (*road_introduces_roadtypes)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_introduces_roadtypes);
	int32_t (*road_introduction_date)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_introduction_date);
	uint64_t (*road_introduction_required_roadtypes)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_introduction_required_roadtypes);
	uint32_t (*road_label)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_label);
	uint16_t (*road_maintenance_multiplier)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_maintenance_multiplier);
	uint64_t (*road_powered_roadtypes)(const RoadTypeInfo *) noexcept OPENTTD_SERVICE_DEFAULT(road_powered_roadtypes);
	const OpenTTDSharedServices *shared;
};
const OpenTTDTypeAvailabilityServices &GetRustTypeAvailabilityServices() noexcept;
extern "C" {
/* Pinned Rust 1.99 can return noncanonical bool bytes for the four Has/Val bit predicates.
 * Their wire results are uint8_t 0/1; logical APIs and callbacks remain bool. */
uint8_t openttd_rust_has_rail_type(const OpenTTDTypeAvailabilityServices *, uint8_t, RailType);
uint8_t openttd_rust_has_any_rail_types_abi(const OpenTTDTypeAvailabilityServices *, uint8_t);
extern "C++" inline bool openttd_rust_has_any_rail_types(const OpenTTDTypeAvailabilityServices *a0, uint8_t a1) { return openttd_rust_has_any_rail_types_abi(a0, a1) != 0; }
uint8_t openttd_rust_val_rail_type(const OpenTTDSharedServices *, RailType);
uint64_t openttd_rust_add_date_rail_types(const OpenTTDTypeAvailabilityServices *, uint64_t, int32_t);
uint64_t openttd_rust_company_rail_types( const OpenTTDTypeAvailabilityServices *, uint8_t, bool);
uint64_t openttd_rust_rail_types( const OpenTTDTypeAvailabilityServices *, bool);
uint8_t openttd_rust_has_road_type(const OpenTTDTypeAvailabilityServices *, uint8_t, RoadType);
uint8_t openttd_rust_has_any_road_types_abi(const OpenTTDTypeAvailabilityServices *, uint8_t, RoadTramType);
extern "C++" inline bool openttd_rust_has_any_road_types(const OpenTTDTypeAvailabilityServices *a0, uint8_t a1, RoadTramType a2) { return openttd_rust_has_any_road_types_abi(a0, a1, a2) != 0; }
uint8_t openttd_rust_val_road_type(const OpenTTDSharedServices *, RoadType);
uint64_t openttd_rust_add_date_road_types(const OpenTTDTypeAvailabilityServices *, uint64_t, int32_t);
uint64_t openttd_rust_company_road_types( const OpenTTDTypeAvailabilityServices *, uint8_t, bool);
uint64_t openttd_rust_road_types( const OpenTTDTypeAvailabilityServices *, bool);
}
#endif
