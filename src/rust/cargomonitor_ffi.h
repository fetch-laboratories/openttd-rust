/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargomonitor_ffi.h Process-wide cargo-monitor owner. */
#ifndef RUST_CARGOMONITOR_FFI_H
#define RUST_CARGOMONITOR_FFI_H
#include <cstdint>
/* Serialized by the game-state mutex. Rust panics abort. */
extern "C" {
uint32_t openttd_rust_monitor_encode_industry(uint8_t, uint8_t, uint16_t);
uint32_t openttd_rust_monitor_encode_town(uint8_t, uint8_t, uint16_t);
uint8_t openttd_rust_monitor_company(uint32_t);
uint8_t openttd_rust_monitor_cargo(uint32_t);
uint16_t openttd_rust_monitor_industry(uint32_t);
uint16_t openttd_rust_monitor_town(uint32_t);
void openttd_rust_monitor_clear_pickups(uint8_t);
void openttd_rust_monitor_clear_deliveries(uint8_t);
int32_t openttd_rust_monitor_pickup(uint32_t, bool);
int32_t openttd_rust_monitor_delivery(uint32_t, bool);
}
#endif /* RUST_CARGOMONITOR_FFI_H */
