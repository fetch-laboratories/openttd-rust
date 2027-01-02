/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_commands.cpp Native ordinary command lifecycle services for Rust. */
#include "../stdafx.h"
#include "command_post_table.h"
#include "command_services.h"
#include "command_services_table.h"
#include "company_adapter.h"
#include "landscape_command_ffi.h"
#include "services_ffi.h"
#include "session_ffi.h"
#include "../command_func.h"
#include "../command_type.h"
#include "../safeguards.h"

const OpenTTDCommandServices &GetRustCommandServices() noexcept
{
	static const OpenTTDCommandServices services{
		.company = []() noexcept { return &GetRustCompanyServices(); },
		.finance = &GetRustCompanyFinanceServices(),
		.landscape_commands = []() noexcept { return &GetRustLandscapeCommandServices(); },
		.shared = &GetRustSharedServices(),
	};
	return services;
}
const OpenTTDCommandServices *RustCommandServices() noexcept { return &GetRustCommandServices(); }

#include "service_table_check.hpp"
#include "abi-visit-OpenTTDCommandServices.hpp"

bool CheckAbi_command_services()
{
	return AbiServicesComplete(GetRustCommandServices());
}
