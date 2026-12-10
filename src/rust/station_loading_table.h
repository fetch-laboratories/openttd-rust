/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_loading_table.h The native leaves of the Rust loading and unloading owner, for the files that fill them. */
#ifndef RUST_STATION_LOADING_TABLE_H
#define RUST_STATION_LOADING_TABLE_H
#include "station_service_ffi.h"
struct OpenTTDStationLoading {
	const OpenTTDCargoStorageServices *cargo;
	OpenTTDCargoCapacity (*cargo_capacity)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_capacity);
	uint8_t (*cargo_type)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_type);
	OpenTTDLoadingControl (*control)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(control);
	OpenTTDNativeCargoPayment * (*create_payment)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(create_payment);
	void (*delete_payment)(OpenTTDNativeCargoPayment *) noexcept OPENTTD_SERVICE_DEFAULT(delete_payment);
	uint16_t *(*fill_percent_te_id)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(fill_percent_te_id);
	OpenTTDNativeCargoPayment * (*get_payment)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(get_payment);
	OpenTTDLoadingPart (*part)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(part);
	bool (*passenger_cargo)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(passenger_cargo);
	void (*set_cargo_unloading)(OpenTTDVehicle *, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_cargo_unloading);
	void (*set_load_ticks)(OpenTTDVehicle *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_load_ticks);
	void (*set_loading_finished)(OpenTTDVehicle *, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_loading_finished);
	void (*set_stop)(OpenTTDVehicle *, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_stop);
	uint16_t (*show_filling_percent)(int32_t, int32_t, int32_t, uint8_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(show_filling_percent);
	bool (*station_length_penalty)() noexcept OPENTTD_SERVICE_DEFAULT(station_length_penalty);
	uint8_t (*unload_type)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(unload_type);
	void (*update_filling_percent)(uint16_t, uint8_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(update_filling_percent);
	const OpenTTDVehicleServices *vehicle;
	OpenTTDLoadingWait (*wait_observation)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(wait_observation);
};
#endif /* RUST_STATION_LOADING_TABLE_H */
