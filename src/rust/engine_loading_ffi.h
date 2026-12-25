/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file engine_loading_ffi.h Engine definition while NewGRFs load, and its native leaves. */
#ifndef RUST_ENGINE_LOADING_FFI_H
#define RUST_ENGINE_LOADING_FFI_H
#include "../engine_base.h"
#include "engine_ffi.h"
#include "newgrf_vehicle_ffi.h"
#include "newgrf_global_ffi.h"
struct OpenTTDEngineMappingView { const EngineIDMapping *data; size_t size; };
/** Native leaves do not throw. All IDs returned across the ABI are scalars. */
struct RustPoolCore;
#include "abi-table-engine_loading_services.h"
const OpenTTDEngineLoadingServices &GetRustEngineLoadingServices() noexcept;
extern "C" {
uint8_t openttd_rust_engine_reset_config_abi(const OpenTTDEngineLoadingServices *);
extern "C++" inline bool openttd_rust_engine_reset_config(const OpenTTDEngineLoadingServices *a0) { return openttd_rust_engine_reset_config_abi(a0) != 0; }
const OpenTTDEngine *openttd_rust_get_new_engine(const OpenTTDEngineLoadingServices *, const GRFFile *, VehicleType, uint16_t, bool);
uint16_t openttd_rust_engine_new_id(const OpenTTDEngineLoadingServices *, const GRFFile *, VehicleType, uint16_t);
OpenTTDEngineMappingView openttd_rust_engine_mappings(uint8_t);
uint16_t openttd_rust_engine_mapping_get(uint8_t, uint16_t, uint32_t);
}
#endif
