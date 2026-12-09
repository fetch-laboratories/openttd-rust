struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDCompanyFinanceServices;
/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engine_ffi.h Engine lifecycle's synchronous typed boundary. */
#ifndef RUST_ENGINE_FFI_H
#define RUST_ENGINE_FFI_H
#include "service_defaults.hpp"
#include "services_ffi.h"
#include "engine_lifecycle.hpp"
#include "../engine_type.h"
#include "../vehicle_type.h"
struct OpenTTDEngine;
struct OpenTTDCompanyServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDTypeAvailabilityServices;
struct OpenTTDCommandCost;
/** The tables and the unported GUI callees the engine bodies use. Every callback is
 * noexcept; script events only enqueue, no VM executes. No owner borrow survives any
 * callback. */
struct OpenTTDEngineServices {
	void (*add_remove_engine_from_autoreplace_and_build_windows)(VehicleType) noexcept OPENTTD_SERVICE_DEFAULT(add_remove_engine_from_autoreplace_and_build_windows);
	const OpenTTDEngineCapabilitiesServices *capabilities;
	const OpenTTDCompanyServices *company;
	uint32_t (*get_engine_category_name)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(get_engine_category_name);
	const OpenTTDRandomServices *rng;
	const OpenTTDSharedServices *shared;
	void (*show_engine_preview_window)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(show_engine_preview_window);
	const OpenTTDTypeAvailabilityServices *types;
};
const OpenTTDEngineServices &EngineServices() noexcept;
extern "C" {
uint8_t openttd_rust_engine_enabled_abi(const OpenTTDEngineServices *, const OpenTTDEngine *);
extern "C++" inline bool openttd_rust_engine_enabled(const OpenTTDEngineServices *a0, const OpenTTDEngine *a1) { return openttd_rust_engine_enabled_abi(a0, a1) != 0; }
uint8_t openttd_rust_engine_variant_hidden_abi(const OpenTTDEngineServices *, const OpenTTDEngine *, uint8_t);
extern "C++" inline bool openttd_rust_engine_variant_hidden(const OpenTTDEngineServices *a0, const OpenTTDEngine *a1, uint8_t a2) { return openttd_rust_engine_variant_hidden_abi(a0, a1, a2) != 0; }
void openttd_rust_engine_reliability(const OpenTTDEngineServices *, const OpenTTDEngine *, bool);
void openttd_rust_engine_aging_stops(const OpenTTDEngineServices *);
void openttd_rust_engine_start_one(const OpenTTDEngineServices *, const OpenTTDEngine *, OpenTTDCalendarYMD, uint32_t);
void openttd_rust_engine_start_all(const OpenTTDEngineServices *);
void openttd_rust_engine_monthly(const OpenTTDEngineServices *);
void openttd_rust_engine_clear_hidden(const OpenTTDEngineServices *, uint8_t);
void openttd_rust_engine_visibility(const OpenTTDEngineServices *, OpenTTDCommandCost *, uint16_t, uint16_t, bool);
void openttd_rust_engine_want_preview(const OpenTTDEngineServices *, OpenTTDCommandCost *, uint16_t, uint16_t);
void openttd_rust_engine_control(const OpenTTDEngineServices *, OpenTTDCommandCost *, uint16_t, uint16_t, uint8_t, bool);
void openttd_rust_engine_rename(const OpenTTDEngineServices *, OpenTTDCommandCost *, uint16_t, uint16_t, OpenTTDByteSpan);
uint8_t openttd_rust_engine_buildable_abi(const OpenTTDEngineServices *, uint16_t, VehicleType, uint8_t);
extern "C++" inline bool openttd_rust_engine_buildable(const OpenTTDEngineServices *a0, uint16_t a1, VehicleType a2, uint8_t a3) { return openttd_rust_engine_buildable_abi(a0, a1, a2, a3) != 0; }
void openttd_rust_engine_check(const OpenTTDEngineServices *);
}
#endif /* RUST_ENGINE_FFI_H */
