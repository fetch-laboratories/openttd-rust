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
struct OpenTTDCommandCostServices {
	void (*add)(OpenTTDCommandCost *, OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(add);
	void (*amount)(OpenTTDCommandCost *, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(amount);
	OpenTTDCommandCost *(*construct)(OpenTTDCommandCostStorage *) noexcept OPENTTD_SERVICE_DEFAULT(construct);
	void (*destroy)(OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(destroy);
	void (*encode_owned_by)(OpenTTDCommandCost *, uint8_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(encode_owned_by);
	void (*error)(OpenTTDCommandCost *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(error);
	void (*error_extra)(OpenTTDCommandCost *, uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(error_extra);
	uint32_t (*error_message)(const OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(error_message);
	void (*error_owner)(OpenTTDCommandCost *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(error_owner);
	void (*error_param)(OpenTTDCommandCost *, uint32_t, uint64_t) noexcept OPENTTD_SERVICE_DEFAULT(error_param);
	ExpensesType (*expense)(const OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(expense);
	void (*expense_money)(OpenTTDCommandCost *, uint8_t, int64_t) noexcept OPENTTD_SERVICE_DEFAULT(expense_money);
	void (*make_error)(OpenTTDCommandCost *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(make_error);
	int64_t (*money)(const OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(money);
	void (*move)(OpenTTDCommandCost *, OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(move);
	void (*set_encoded_message)(OpenTTDCommandCost *, OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(set_encoded_message);
	bool (*success)(const OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(success);
	void (*zero)(OpenTTDCommandCost *) noexcept OPENTTD_SERVICE_DEFAULT(zero);
};
const OpenTTDCommandCostServices &GetRustCommandCostServices() noexcept;
/* Native test support: CommandCost(message) through the production cost writer. */
extern "C" void openttd_test_command_cost_error(const OpenTTDCommandCostServices *, OpenTTDCommandCost *, uint32_t);
#endif /* RUST_COMMAND_COST_FFI_H */
