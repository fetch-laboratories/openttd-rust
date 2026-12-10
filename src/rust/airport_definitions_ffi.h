/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file airport_definitions_ffi.h Canonical native airport definition payloads. */
#ifndef RUST_AIRPORT_DEFINITIONS_FFI_H
#define RUST_AIRPORT_DEFINITIONS_FFI_H
#include "service_defaults.hpp"
#include "override_manager_ffi.h"
#include "../newgrf_airport.h"
struct AirportSpec;
struct AirportTileSpec;
struct AirportTileTable;
struct OpenTTDSharedServices;
struct OpenTTDAirportDefinitionServices {
	AirportSpec * (*airport_base)(uint16_t id) noexcept OPENTTD_SERVICE_DEFAULT(airport_base);
	void (*airport_catchment)(AirportSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_catchment);
	void (*airport_clear)(uint16_t id) noexcept OPENTTD_SERVICE_DEFAULT(airport_clear);
	void (*airport_default)(uint16_t id) noexcept OPENTTD_SERVICE_DEFAULT(airport_default);
	void (*airport_maintenance)(AirportSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_maintenance);
	void (*airport_max_year)(AirportSpec *spec, int32_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_max_year);
	void (*airport_min_year)(AirportSpec *spec, int32_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_min_year);
	void (*airport_name)(AirportSpec *spec, uint16_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_name);
	void (*airport_noise)(AirportSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_noise);
	void (*airport_publish)(uint8_t id, AirportSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(airport_publish);
	void (*airport_size_x)(AirportSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_size_x);
	void (*airport_size_y)(AirportSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_size_y);
	void (*airport_ttdp_type)(AirportSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(airport_ttdp_type);
	void (*layout_assign)(AirportSpec *spec, size_t index, uint8_t rotation, const AirportTileTable *tiles, size_t count) noexcept OPENTTD_SERVICE_DEFAULT(layout_assign);
	void (*layouts_resize)(AirportSpec *spec, size_t count) noexcept OPENTTD_SERVICE_DEFAULT(layouts_resize);
	const OpenTTDSharedServices *shared;
	AirportTileSpec * (*tile_base)(uint8_t id) noexcept OPENTTD_SERVICE_DEFAULT(tile_base);
	void (*tile_callbacks)(AirportTileSpec *spec, uint8_t value) noexcept OPENTTD_SERVICE_DEFAULT(tile_callbacks);
	void (*tile_clear)(uint16_t id) noexcept OPENTTD_SERVICE_DEFAULT(tile_clear);
	void (*tile_clear_animation)(AirportTileSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(tile_clear_animation);
	void (*tile_default)(uint16_t id) noexcept OPENTTD_SERVICE_DEFAULT(tile_default);
	void (*tile_publish)(StationGfx id, AirportTileSpec *spec) noexcept OPENTTD_SERVICE_DEFAULT(tile_publish);
};
void RustAirportTileDefault(uint16_t id) noexcept;
const OpenTTDAirportDefinitionServices &GetAirportDefinitionServices() noexcept;
#endif
