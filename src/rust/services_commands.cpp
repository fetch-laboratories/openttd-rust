/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_commands.cpp Native CommandCost and ordinary command lifecycle services for Rust. */
#include "../stdafx.h"
#include "command_cost_table.h"
#include "command_post_table.h"
#include "command_cost_native_services.h"
#include "command_services.h"
#include "command_services_ffi.h"
#include "company_adapter.h"
#include "company_services.h"
#include "landscape_command_ffi.h"
#include "services_ffi.h"
#include "session_ffi.h"
#include "../command_func.h"
#include "../command_type.h"
#include "../error.h"
#include "../error_func.h"
#include "../gfx_func.h"
#include "../gui.h"
#include "../texteff.hpp"
#include "../safeguards.h"

static_assert(sizeof(CommandCost) <= sizeof(OpenTTDCommandCostStorage));
static_assert(alignof(CommandCost) <= alignof(OpenTTDCommandCostStorage));
const OpenTTDCommandCostServices &GetRustCommandCostServices() noexcept
{
	static const OpenTTDCommandCostServices services{
		.add = [](CommandCost *out, CommandCost *item) noexcept { out->AddCost(std::move(*item)); },
		.amount = [](CommandCost *out, int64_t amount) noexcept { out->AddCost(Money(amount)); },
		.construct = [](OpenTTDCommandCostStorage *p) noexcept { return std::construct_at(reinterpret_cast<CommandCost *>(p)); },
		.destroy = [](CommandCost *p) noexcept { std::destroy_at(p); },
		.error = OpenTTDCommandCostError,
		.error_extra = [](CommandCost *out, uint32_t message, uint32_t extra_message) noexcept { *out = CommandCost(message, extra_message); },
		.error_message = [](const CommandCost *cost) noexcept { return cost->GetErrorMessage(); },
		.error_owner = [](CommandCost *out, uint8_t owner) noexcept { out->SetErrorOwner(Owner(owner)); },
		.error_param = [](CommandCost *out, uint32_t message, uint64_t parameter) noexcept { *out = CommandCostWithParam(message, parameter); },
		.expense = [](const CommandCost *cost) noexcept -> uint8_t { return cost->GetExpensesType(); },
		.expense_money = [](CommandCost *out, uint8_t expense, int64_t amount) noexcept { OpenTTDCommandCostExpenseMoney(out, static_cast<ExpensesType>(expense), Money(amount)); },
		.make_error = [](CommandCost *out, uint32_t message) noexcept { out->MakeError(message); },
		.money = [](const CommandCost *cost) noexcept -> int64_t { return cost->GetCost(); },
		.move_cost = [](CommandCost *out, CommandCost *item) noexcept { *out = std::move(*item); },
		.set_encoded_message = [](CommandCost *out, OpenTTDByteSpan message) noexcept { out->SetEncodedMessage(RustEncodedString(message)); },
		.success = OpenTTDCommandCostSuccess,
		.zero = OpenTTDCommandCostZero,
	};
	return services;
}

/* Command lifecycle leaves: input and presentation only. None reenters a command;
 * allocation or error-formatting failure terminates under noexcept. */
static void CommandErrorMessage(OpenTTDByteSpan summary_msg, int32_t x, int32_t y, const OpenTTDCommandCost *res) noexcept
{
	ShowErrorMessage(RustEncodedString(summary_msg), x, y, *const_cast<CommandCost *>(reinterpret_cast<const CommandCost *>(res)));
}
static void CommandEstimate(int64_t cost, int32_t x, int32_t y) noexcept { ShowEstimatedCostOrIncome(cost, x, y); }

const OpenTTDCommandServices &GetRustCommandServices() noexcept
{
	static const OpenTTDCommandServices services{
		.command_flags = [](uint8_t cmd) noexcept { return GetCommandFlags(static_cast<Commands>(cmd)).base(); },
		.command_name = [](uint8_t cmd) noexcept {
			std::string_view name = GetCommandName(static_cast<Commands>(cmd));
			return OpenTTDByteSpan{reinterpret_cast<const uint8_t *>(name.data()), name.size()};
		},
		.command_type = [](uint8_t cmd) noexcept { return GetCommandType(static_cast<Commands>(cmd)); },
		.command_valid = [](uint8_t cmd) noexcept { return IsValidCommand(static_cast<Commands>(cmd)); },
		.company = []() noexcept { return &GetRustCompanyServices(); },
		.cost = &GetRustCommandCostServices(),
		.error_message = CommandErrorMessage,
		.estimate = CommandEstimate,
		.finance = &GetRustCompanyFinanceServices(),
		.infrastructure_dirty = RustInfrastructureDirty,
		.landscape_commands = []() noexcept { return &GetRustLandscapeCommandServices(); },
		.shared = &GetRustSharedServices(),
	};
	return services;
}
const OpenTTDCommandServices *RustCommandServices() noexcept { return &GetRustCommandServices(); }

#include "service_table_check.hpp"
#include "abi-visit-OpenTTDCommandServices.hpp"
#include "abi-visit-OpenTTDCommandCostServices.hpp"

bool CheckAbi_command_services()
{
	return AbiServicesComplete(GetRustCommandServices()) &&
		AbiServicesComplete(GetRustCommandCostServices());
}
