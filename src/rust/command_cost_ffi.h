/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file command_cost_ffi.h Native stack-owned command results shared by Rust ports. */
#ifndef RUST_COMMAND_COST_FFI_H
#define RUST_COMMAND_COST_FFI_H
#include "service_defaults.hpp"
#include <cstdint>
#include "byte_span_ffi.h"
enum ExpensesType : uint8_t;

/* Opaque live native CommandCost. Only native operations construct, inspect or
 * destroy it. Each pointer denotes caller stack storage live for the whole call;
 * mutations/moves preserve all native fields, including encoded error params.
 * These ordinary services are noexcept; environmental failures terminate. */
struct OpenTTDCommandCost;
struct alignas(16) OpenTTDCommandCostStorage { uint8_t storage[128]; };
struct OpenTTDCommandCostServices;
const OpenTTDCommandCostServices &GetRustCommandCostServices() noexcept;
/* Native test support: CommandCost(message) through the production cost writer. */
extern "C" void openttd_test_command_cost_error(const OpenTTDCommandCostServices *, OpenTTDCommandCost *, uint32_t);
#endif /* RUST_COMMAND_COST_FFI_H */
