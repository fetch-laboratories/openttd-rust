/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file command.cpp Handling of commands. */

#include "stdafx.h"
#include "command_func.h"
#include "strings_func.h"
#include "company_func.h"

#include "rust/command_services_ffi.h"
#include "rust/command_post_table.h"
#include "rust/depot_ffi.h"
#include "rust/network_command_ffi.h"
#include "rust/session_ffi.h"
#include "rust/signs_ffi.h"
#include "rust/vehicle_refit_ffi.h"

#include "safeguards.h"

/**
 * Adds the cost of the given command return value to this cost.
 * Also takes a possible error message when it is set.
 * @param ret The command to add the cost of.
 */
void CommandCost::AddCost(CommandCost &&ret)
{
	this->AddCost(ret.cost);
	if (this->success && !ret.success) {
		this->message = ret.message;
		this->encoded_message = std::move(ret.encoded_message);
		this->success = false;
	}
}

/**
 * Return an error status, with string and parameter.
 * @param str StringID of error.
 * @param value Single parameter for error.
 * @returns CommandCost representing the error.
 */
CommandCost CommandCostWithParam(StringID str, uint64_t value)
{
	CommandCost error = CommandCost(str);
	if (IsLocalCompany()) {
		error.SetEncodedMessage(GetEncodedString(str, value));
	}
	return error;
}

static_assert(CMD_END == 145);
/** Constant initialized: the binding below runs in no known order with the other tables. */
static constinit const OpenTTDCommandPostServices _rust_command_post_services{
	.command = RustCommandServices,
	.depots = []() noexcept { return &GetRustDepotServices(); },
	.network = []() noexcept { return &GetRustNetworkCommandServices(); },
	.session = []() noexcept { return &GetRustSessionServices(); },
	.signs = []() noexcept { return &GetRustSignServices(); },
	.vehicle_clone = []() noexcept { return &GetRustVehicleCloneServices(); },
};
const OpenTTDCommandPostServices &GetRustCommandPostServices() noexcept { return _rust_command_post_services; }
[[maybe_unused]] static const bool _rust_command_post_bound = (openttd_rust_command_post_bind(&_rust_command_post_services), true);

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDCommandPostServices.hpp"
bool CheckAbi_command_post() { return AbiServicesComplete(GetRustCommandPostServices()); }
