/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_vehicle_ffi.h The Rust vehicle scope record and the vehicle resolver exports C++ calls. */
#ifndef RUST_NEWGRF_VEHICLE_FFI_H
#define RUST_NEWGRF_VEHICLE_FFI_H
#include "../direction_type.h"
#include "../engine_type.h"
#include "../vehicle_type.h"
struct OpenTTDVehicle;
struct OpenTTDResolverObject;
struct OpenTTDVehicleResolverServices;
struct SpriteGroup;
struct VehicleSpriteSeq;
/* The scope record, defined once in Rust (`newgrf_vehicle.rs`); the C++ VehicleScopeResolver
 * embeds it. Calls hold the game-state mutex. */
#include "abi-record-vehicle_resolver.h"
const OpenTTDVehicleResolverServices &GetRustVehicleResolverServices() noexcept;
extern "C" {
void openttd_rust_vehicle_invalidate_newgrf_cache(const OpenTTDVehicle *);
void openttd_rust_vehicle_invalidate_newgrf_cache_of_chain(const OpenTTDVehicle *);
void openttd_rust_vehicle_grf_fill(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *);
void openttd_rust_vehicle_resolver_object(const OpenTTDVehicleResolverServices *, OpenTTDResolverObject *, const OpenTTDVehicleScopeResolver *, uint8_t);
uint8_t openttd_rust_vehicle_resolver_scope(const OpenTTDVehicleScopeResolver *, const OpenTTDVehicleScopeResolver *, OpenTTDVehicleScopeResolver *, const uint8_t *, uint8_t, uint8_t);
uint32_t openttd_rust_vehicle_scope_variable(const OpenTTDVehicleResolverServices *, const OpenTTDVehicleScopeResolver *, OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
const SpriteGroup *openttd_rust_vehicle_wagon_override(const OpenTTDVehicleResolverServices *, uint16_t, uint8_t, uint16_t);
uint16_t openttd_rust_vehicle_callback(const OpenTTDVehicleResolverServices *, uint16_t, uint32_t, uint32_t, uint16_t, const OpenTTDVehicle *, int32_t *, size_t);
void openttd_rust_vehicle_get_image(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, Direction, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_custom_rotor_sprite(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_custom_rotor_icon(const OpenTTDVehicleResolverServices *, uint16_t, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_rail_icon(const OpenTTDVehicleResolverServices *, uint16_t, bool, int *, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_road_veh_icon(const OpenTTDVehicleResolverServices *, uint16_t, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_ship_icon(const OpenTTDVehicleResolverServices *, uint16_t, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_aircraft_icon(const OpenTTDVehicleResolverServices *, uint16_t, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_vehicle_randomise(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, uint8_t);
}
#endif /* RUST_NEWGRF_VEHICLE_FFI_H */
