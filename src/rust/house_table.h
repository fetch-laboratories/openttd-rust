/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file house_table.h The native services of the Rust house lifecycle owner, for the file that fills them. */
#ifndef RUST_HOUSE_TABLE_H
#define RUST_HOUSE_TABLE_H
#include "house_ffi.h"
/* Synchronous noexcept services; callbacks and commands may reenter Rust,
 * which holds no owner or map reference across any of them. */
struct OpenTTDHouseServices {
	const OpenTTDCommandCostServices *cost;
	const OpenTTDCommandServices *commands;
	const OpenTTDTownAuthorityServices *authority;
	OpenTTDHouseEntry (*entry)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(entry);
	OpenTTDHouseLoopTile (*loop_tile)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(loop_tile);
	bool (*completed)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(completed);
	bool (*is_protected)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(is_protected);
	OpenTTDHouseLift (*lift)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(lift);
	OpenTTDHouseConstruction (*construction)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(construction);
	OpenTTDHouseCache (*cache)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(cache);
	OpenTTDHouseAge (*age)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(age);
	uint8_t (*processing)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(processing);
	OpenTTDTownRef (*town)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(town);
	void (*inc_construction)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(inc_construction);
	void (*reset_age)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(reset_age);
	void (*set_age)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_age);
	void (*set_lift_destination)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_lift_destination);
	void (*halt_lift)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(halt_lift);
	void (*dec_processing)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(dec_processing);
	void (*set_processing)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_processing);
	void (*set_random_bits)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_random_bits);
	void (*set_random_triggers)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_random_triggers);

	uint32_t (*scale_cargo)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(scale_cargo);
	uint8_t (*cargogen_mode)() noexcept OPENTTD_SERVICE_DEFAULT(cargogen_mode);
	uint8_t (*place_houses)() noexcept OPENTTD_SERVICE_DEFAULT(place_houses);
};
#endif /* RUST_HOUSE_TABLE_H */
