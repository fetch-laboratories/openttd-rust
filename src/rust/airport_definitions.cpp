/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file airport_definitions.cpp Native storage leaves for airport loading. */
#include "../stdafx.h"
#include "airport_definitions_ffi.h"
#include "../newgrf_airport.h"
#include "../newgrf_airporttiles.h"
#include "newgrf_bytereader_services.h"
#include "services_newgrf.h"
#include "services_station.h"
#include "../safeguards.h"
const OpenTTDAirportDefinitionServices &GetAirportDefinitionServices() noexcept
{
	static const OpenTTDAirportDefinitionServices services{
		.airport_base = RustAirportSpec<AirportSpec *>,
		.airport_catchment = [](AirportSpec *spec, uint8_t value) noexcept -> void { spec->catchment = value; },
		.airport_clear = [](uint16_t id) noexcept -> void { *AirportSpec::RustRawSpec(id) = AirportSpec{}; },
		.airport_default = [](uint16_t id) noexcept -> void { extern const AirportSpec _origin_airport_specs[NEW_AIRPORT_OFFSET]; *AirportSpec::RustRawSpec(id) = _origin_airport_specs[id]; },
		.airport_maintenance = [](AirportSpec *spec, uint16_t value) noexcept -> void { spec->maintenance_cost = value; },
		.airport_max_year = [](AirportSpec *spec, int32_t value) noexcept -> void { spec->max_year = TimerGameCalendar::Year{value}; },
		.airport_min_year = [](AirportSpec *spec, int32_t value) noexcept -> void { spec->min_year = TimerGameCalendar::Year{value}; },
		.airport_name = RustSpecRegisterName<AirportSpec>,
		.airport_noise = [](AirportSpec *spec, uint8_t value) noexcept -> void { spec->noise_level = value; },
		.airport_publish = [](uint8_t id, AirportSpec *spec) noexcept -> void { *AirportSpec::RustRawSpec(id) = std::move(*spec); },
		.airport_set_substitute = RustSpecSetSubstitute<AirportSpec>,
		.airport_size_x = [](AirportSpec *spec, uint8_t value) noexcept -> void { spec->size_x = value; },
		.airport_size_y = [](AirportSpec *spec, uint8_t value) noexcept -> void { spec->size_y = value; },
		.airport_ttdp_type = [](AirportSpec *spec, uint8_t value) noexcept -> void { spec->ttd_airport_type = static_cast<TTDPAirportType>(value); },
		.layout_assign = [](AirportSpec *spec, size_t index, uint8_t rotation, const AirportTileTable *tiles, size_t count) noexcept -> void { auto &layout = spec->layouts[index]; layout.rotation = static_cast<Direction>(rotation); layout.tiles.assign(tiles, tiles + count); },
		.layouts_resize = [](AirportSpec *spec, size_t count) noexcept -> void { spec->layouts.clear(); spec->layouts.resize(count); },
		.reader = &GetRustByteReaderServices(),
		.shared = &GetRustSharedServices(),
		.tile_base = RustAirportTileSpec<AirportTileSpec *>,
		.tile_callbacks = [](AirportTileSpec *spec, uint8_t value) noexcept -> void { spec->callback_mask = static_cast<AirportTileCallbackMasks>(value); },
		.tile_clear = [](uint16_t id) noexcept -> void { *const_cast<AirportTileSpec *>(AirportTileSpec::Get(id)) = AirportTileSpec{}; },
		.tile_clear_animation = RustSpecClearAnimation<AirportTileSpec>,
		.tile_default = RustAirportTileDefault,
		.tile_publish = [](StationGfx id, AirportTileSpec *spec) noexcept -> void { *const_cast<AirportTileSpec *>(AirportTileSpec::Get(id)) = std::move(*spec); },
		.tile_set_substitute = RustSpecSetSubstitute<AirportTileSpec>,
	};
	return services;
}
