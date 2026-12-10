/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_vehicle_ffi.h The Rust vehicle scope record, the shell's NewGRF cache and the vehicle resolver exports C++ calls. */
#ifndef RUST_NEWGRF_VEHICLE_FFI_H
#define RUST_NEWGRF_VEHICLE_FFI_H
#include "../engine_type.h"
struct NewGRFCache;
struct OpenTTDVehicle;
struct OpenTTDResolverObject;
struct OpenTTDVehicleResolverServices;
struct SpriteGroup;
/* The scope record, defined once in Rust (`newgrf_vehicle.rs`); the C++ VehicleScopeResolver
 * embeds it. Calls hold the game-state mutex. */
#include "abi-record-vehicle_resolver.h"
const OpenTTDVehicleResolverServices &GetRustVehicleResolverServices() noexcept;
extern "C" {
NewGRFCache *openttd_rust_vehicle_grf_cache_new();
void openttd_rust_vehicle_grf_cache_delete(NewGRFCache *);
uint8_t *openttd_rust_vehicle_visual_cache(NewGRFCache *);
void openttd_rust_vehicle_invalidate_newgrf_cache(const OpenTTDVehicle *);
void openttd_rust_vehicle_invalidate_newgrf_cache_of_chain(const OpenTTDVehicle *);
void openttd_rust_vehicle_grf_fill(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *);
void openttd_rust_vehicle_resolver_object(const OpenTTDVehicleResolverServices *, OpenTTDResolverObject *, const OpenTTDVehicleScopeResolver *, uint8_t);
uint8_t openttd_rust_vehicle_resolver_scope(const OpenTTDVehicleScopeResolver *, const OpenTTDVehicleScopeResolver *, OpenTTDVehicleScopeResolver *, const uint8_t *, uint8_t, uint8_t);
void openttd_rust_vehicle_scope_set(OpenTTDVehicleScopeResolver *, const OpenTTDVehicle *);
uint32_t openttd_rust_vehicle_scope_variable(const OpenTTDVehicleResolverServices *, const OpenTTDVehicleScopeResolver *, OpenTTDResolverObject *, uint8_t, uint32_t, bool *);
uint32_t openttd_rust_vehicle_random_bits(const OpenTTDVehicleResolverServices *, const OpenTTDVehicleScopeResolver *);
uint32_t openttd_rust_vehicle_random_triggers(const OpenTTDVehicleResolverServices *, const OpenTTDVehicleScopeResolver *);
const SpriteGroup *openttd_rust_vehicle_wagon_override(const OpenTTDVehicleResolverServices *, uint16_t, uint8_t, uint16_t);
uint16_t openttd_rust_vehicle_callback(const OpenTTDVehicleResolverServices *, uint16_t, uint32_t, uint32_t, uint16_t, const OpenTTDVehicle *, const OpenTTDVehicle *, bool, int32_t *, size_t);
int32_t openttd_rust_vehicle_property(const OpenTTDVehicleResolverServices *, uint16_t, uint8_t, int32_t, const OpenTTDVehicle *, bool);
int8_t openttd_rust_vehicle_build_probability(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, uint16_t, uint8_t);
void openttd_rust_vehicle_randomise(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, uint8_t);
}
#endif /* RUST_NEWGRF_VEHICLE_FFI_H */
