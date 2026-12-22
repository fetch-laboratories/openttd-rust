/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargo_payment_ffi.h Rust payment lifetime and cargo delivery services. */
#ifndef RUST_CARGO_PAYMENT_FFI_H
#define RUST_CARGO_PAYMENT_FFI_H
#include "service_defaults.hpp"
#include <cstdint>
struct OpenTTDVehicle;
struct OpenTTDCompanyFinanceServices;
struct OpenTTDVehicleServices;
struct OpenTTDCargoRegistryServices;
struct OpenTTDSubsidyServices;
struct OpenTTDIndustryResolverServices;
struct Station;
struct OpenTTDTownHandle;
struct OpenTTDCargoStorageServices;
struct CargoPacket;

struct CargoPayment;
#include "call_ffi.h"
struct OpenTTDCargoServices;
const OpenTTDCargoServices &GetRustCargoServices() noexcept;
extern "C" {
struct RustPoolCore *OPENTTD_RUST_CALL openttd_rust_cargo_payment_pool();
void OPENTTD_RUST_CALL openttd_rust_cargo_payment_delete(CargoPayment *, const OpenTTDCargoServices *);
/* For the consoles only: CargoPayment::PayFinalDelivery for a packet. */
void OPENTTD_RUST_CALL openttd_rust_cargo_payment_final(const OpenTTDCargoStorageServices *, CargoPayment *, uint8_t, CargoPacket *, uint32_t, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_cargo_income(const OpenTTDCargoServices *, uint32_t, uint32_t, uint16_t, uint8_t);
}
#endif /* RUST_CARGO_PAYMENT_FFI_H */
