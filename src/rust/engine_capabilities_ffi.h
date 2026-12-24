/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file engine_capabilities_ffi.h Synchronous engine and articulated query services. */
#ifndef RUST_ENGINE_CAPABILITIES_FFI_H
#define RUST_ENGINE_CAPABILITIES_FFI_H
#include "newgrf_vehicle_ffi.h"
#include "engine_ffi.h"
struct OpenTTDEngineLoadingServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicleServices;
struct RustPoolDescriptor;
struct OpenTTDEngineCapabilitiesServices {
	const OpenTTDVehicleServices *vehicles;
	const OpenTTDEngineLoadingServices *(*loading)() noexcept OPENTTD_SERVICE_DEFAULT(loading);
	OpenTTDVehicle *(*new_temporary)() noexcept OPENTTD_SERVICE_DEFAULT(new_temporary);
	const RustPoolDescriptor *const *pool; ///< `&_engine_pool.descriptor`.
	const OpenTTDSharedServices *shared;
};
const OpenTTDEngineCapabilitiesServices &GetRustEngineCapabilitiesServices() noexcept;
extern "C" {
void openttd_rust_engine_copy_temp_data(const OpenTTDEngineCapabilitiesServices *);
void openttd_rust_engine_reset_temp_data();
uint32_t openttd_rust_engine_grfid(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
int64_t openttd_rust_engine_running_cost(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
int64_t openttd_rust_engine_cost(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
uint32_t openttd_rust_engine_display_max_speed(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
uint32_t openttd_rust_engine_power(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
uint32_t openttd_rust_engine_display_weight(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
uint32_t openttd_rust_engine_display_max_te(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
int32_t openttd_rust_engine_life_days(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
uint16_t openttd_rust_engine_range(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
uint8_t openttd_rust_engine_can_carry_abi(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *);
extern "C++" inline bool openttd_rust_engine_can_carry(const OpenTTDEngineCapabilitiesServices *a0, const OpenTTDEngine *a1) { return openttd_rust_engine_can_carry_abi(a0, a1) != 0; }
uint32_t openttd_rust_engine_capacity(const OpenTTDEngineCapabilitiesServices *, const OpenTTDEngine *, const OpenTTDVehicle *, uint16_t *);
uint8_t openttd_rust_engine_refittable_abi(const OpenTTDEngineCapabilitiesServices *, uint16_t);
extern "C++" inline bool openttd_rust_engine_refittable(const OpenTTDEngineCapabilitiesServices *a0, uint16_t a1) { return openttd_rust_engine_refittable_abi(a0, a1) != 0; }
uint32_t openttd_rust_articulated_count(const OpenTTDEngineCapabilitiesServices *, uint16_t, bool);
void openttd_rust_articulated_capacity(const OpenTTDEngineCapabilitiesServices *, uint16_t, uint32_t *);
uint64_t openttd_rust_articulated_cargoes(const OpenTTDEngineCapabilitiesServices *, uint16_t);
uint8_t openttd_rust_articulated_refittable_abi(const OpenTTDEngineCapabilitiesServices *, uint16_t);
extern "C++" inline bool openttd_rust_articulated_refittable(const OpenTTDEngineCapabilitiesServices *a0, uint16_t a1) { return openttd_rust_articulated_refittable_abi(a0, a1) != 0; }
void openttd_rust_articulated_refit_masks(const OpenTTDEngineCapabilitiesServices *, uint16_t, bool, uint64_t *, uint64_t *);
uint64_t openttd_rust_articulated_refit_union(const OpenTTDEngineCapabilitiesServices *, uint16_t, bool);
uint64_t openttd_rust_articulated_live_cargoes(const OpenTTDEngineCapabilitiesServices *, const OpenTTDVehicle *, uint8_t *);
}
#endif
