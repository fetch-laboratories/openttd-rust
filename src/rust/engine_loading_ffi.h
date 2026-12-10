/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file engine_loading_ffi.h Engine definition while NewGRFs load, and its native leaves. */
#ifndef RUST_ENGINE_LOADING_FFI_H
#define RUST_ENGINE_LOADING_FFI_H
#include "../engine_base.h"
#include "engine_ffi.h"
#include "newgrf_vehicle_ffi.h"
#include "newgrf_global_ffi.h"
struct OpenTTDByteReaderServices;
class ByteReader;
struct OpenTTDEngineMappingView { const EngineIDMapping *data; size_t size; };
/** Native leaves do not throw. All IDs returned across the ABI are scalars. */
struct OpenTTDCompanyIdentityServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDEngineLoadingServices {
	const OpenTTDEngineCapabilitiesServices *capabilities;
	const OpenTTDCompanyIdentityServices *identity;
	const OpenTTDVehicleResolverServices *resolver;
	const OpenTTDSharedServices *shared;

	const uint8_t *engine_counts;
	const uint8_t *engine_offsets;

	bool (*can_allocate_item)() noexcept OPENTTD_SERVICE_DEFAULT(can_allocate_item);
	void (*clean_pool)() noexcept OPENTTD_SERVICE_DEFAULT(clean_pool);
	const OpenTTDEngine *(*construct)(VehicleType, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(construct);
	void (*construct_at)(VehicleType, uint16_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(construct_at);
	GRFFile *(*get_file_by_grfid)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(get_file_by_grfid);
	SoundID (*get_new_grf_sound_id)(const GRFFile *, SoundID) noexcept OPENTTD_SERVICE_DEFAULT(get_new_grf_sound_id);
	size_t (*get_num_items)() noexcept OPENTTD_SERVICE_DEFAULT(get_num_items);
	size_t (*get_pool_size)() noexcept OPENTTD_SERVICE_DEFAULT(get_pool_size);
	bool (*is_valid_image_index_aircraft)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(is_valid_image_index_aircraft);
	bool (*is_valid_image_index_road)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(is_valid_image_index_road);
	bool (*is_valid_image_index_ship)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(is_valid_image_index_ship);
	bool (*is_valid_image_index_train)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(is_valid_image_index_train);
	void (*order_sort)(uint16_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(order_sort);
	void (*reload_newgrf_data)() noexcept OPENTTD_SERVICE_DEFAULT(reload_newgrf_data);
};
const OpenTTDEngineLoadingServices &GetRustEngineLoadingServices() noexcept;
void RustVehicleOrderSort(uint16_t *, size_t) noexcept;
extern "C" {
int32_t openttd_rust_aircraft_vehicle_change_info(const OpenTTDEngineLoadingServices *, const OpenTTDByteReaderServices *, const GRFFile *, uint32_t, uint32_t, int32_t, ByteReader *);
int32_t openttd_rust_rail_vehicle_change_info(const OpenTTDEngineLoadingServices *, const OpenTTDByteReaderServices *, const GRFFile *, uint32_t, uint32_t, int32_t, ByteReader *);
int32_t openttd_rust_road_vehicle_change_info(const OpenTTDEngineLoadingServices *, const OpenTTDByteReaderServices *, const GRFFile *, uint32_t, uint32_t, int32_t, ByteReader *);
int32_t openttd_rust_ship_vehicle_change_info(const OpenTTDEngineLoadingServices *, const OpenTTDByteReaderServices *, const GRFFile *, uint32_t, uint32_t, int32_t, ByteReader *);
uint32_t openttd_rust_engine_file_badge(const OpenTTDEngineLoadingServices *, const GRFFile *, uint32_t);
uint8_t openttd_rust_engine_reset_config_abi(const OpenTTDEngineLoadingServices *);
extern "C++" inline bool openttd_rust_engine_reset_config(const OpenTTDEngineLoadingServices *a0) { return openttd_rust_engine_reset_config_abi(a0) != 0; }
void openttd_rust_engine_set_override(uint32_t, uint32_t);
const OpenTTDEngine *openttd_rust_get_new_engine(const OpenTTDEngineLoadingServices *, const GRFFile *, VehicleType, uint16_t, bool);
uint16_t openttd_rust_engine_new_id(const OpenTTDEngineLoadingServices *, const GRFFile *, VehicleType, uint16_t);
OpenTTDEngineMappingView openttd_rust_engine_mappings(uint8_t);
void openttd_rust_engine_mapping_clear();
void openttd_rust_engine_mapping_defaults(const OpenTTDEngineLoadingServices *);
uint16_t openttd_rust_engine_mapping_get(uint8_t, uint16_t, uint32_t);
void openttd_rust_engine_mapping_set(uint8_t, uint16_t, uint32_t, uint8_t, uint16_t);
uint8_t openttd_rust_engine_override_get_abi(uint32_t, uint32_t *);
extern "C++" inline bool openttd_rust_engine_override_get(uint32_t a0, uint32_t *a1) { return openttd_rust_engine_override_get_abi(a0, a1) != 0; }
}
#endif
