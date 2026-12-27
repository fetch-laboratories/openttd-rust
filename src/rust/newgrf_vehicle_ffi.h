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
/** The one immutable process-wide table of the vehicle resolver, whose address the vehicle table holds. */
extern const OpenTTDVehicleResolverServices _rust_vehicle_resolver_services;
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
void openttd_rust_draw_vehicle_engine(int left, int right, int preferred_x, int y, uint16_t engine, PaletteID, EngineImageType);
void openttd_rust_get_engine_sprite_size(uint16_t engine, uint *width, uint *height, int *xoffs, int *yoffs, EngineImageType);
PaletteID openttd_rust_get_engine_palette(uint16_t engine, uint8_t company);
PaletteID openttd_rust_get_vehicle_palette(const OpenTTDVehicle *);
int openttd_rust_ground_display_image_width(const OpenTTDVehicle *, Point *offset);
int openttd_rust_train_cursor_image_offset(const OpenTTDVehicle *);
void openttd_rust_custom_rotor_sprite(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, EngineImageType, VehicleSpriteSeq *);
void openttd_rust_vehicle_randomise(const OpenTTDVehicleResolverServices *, const OpenTTDVehicle *, uint8_t);
}
#endif /* RUST_NEWGRF_VEHICLE_FFI_H */
