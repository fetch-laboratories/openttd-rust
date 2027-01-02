/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_vehicle_ffi.h The vehicle resolver exports C++ calls. */
#ifndef RUST_NEWGRF_VEHICLE_FFI_H
#define RUST_NEWGRF_VEHICLE_FFI_H
#include "../direction_type.h"
#include "../engine_type.h"
#include "../vehicle_type.h"
struct OpenTTDVehicle;
struct OpenTTDVehicleResolverServices;
struct SpriteGroup;
struct VehicleSpriteSeq;
/** The one immutable process-wide table of the vehicle resolver, whose address the vehicle table holds. */
extern const OpenTTDVehicleResolverServices _rust_vehicle_resolver_services;
const OpenTTDVehicleResolverServices &GetRustVehicleResolverServices() noexcept;
extern "C" {
const SpriteGroup *openttd_rust_vehicle_wagon_override(const OpenTTDVehicleResolverServices *, uint16_t, uint8_t, uint16_t);
uint16_t openttd_rust_vehicle_callback(const OpenTTDVehicleResolverServices *, uint16_t, uint32_t, uint32_t, uint16_t, const OpenTTDVehicle *, int32_t *, size_t);
void openttd_rust_vehicle_randomise(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, uint8_t);
}
#endif /* RUST_NEWGRF_VEHICLE_FFI_H */
