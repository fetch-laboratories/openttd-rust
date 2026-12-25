/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file services_commands.cpp Native CommandCost and ordinary command lifecycle services for Rust. */
#include "../stdafx.h"
#include "command_cost_ffi.h"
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

static CommandCost *NativeCost(OpenTTDCommandCost *cost) noexcept { return reinterpret_cast<CommandCost *>(cost); }
static const CommandCost *NativeCost(const OpenTTDCommandCost *cost) noexcept { return reinterpret_cast<const CommandCost *>(cost); }
static_assert(sizeof(CommandCost) <= sizeof(OpenTTDCommandCostStorage));
static_assert(alignof(CommandCost) <= alignof(OpenTTDCommandCostStorage));
static OpenTTDCommandCost *CostConstruct(OpenTTDCommandCostStorage *p) noexcept { return reinterpret_cast<OpenTTDCommandCost *>(std::construct_at(reinterpret_cast<CommandCost *>(p))); }
static void CostDestroy(OpenTTDCommandCost *p) noexcept { std::destroy_at(reinterpret_cast<CommandCost *>(p)); }
static void CostZero(OpenTTDCommandCost *out) noexcept { OpenTTDCommandCostZero(NativeCost(out)); }
static void CostError(OpenTTDCommandCost *out, uint32_t message) noexcept { OpenTTDCommandCostError(NativeCost(out), message); }
static void CostExpenseMoney(OpenTTDCommandCost *out, uint8_t expense, int64_t amount) noexcept { OpenTTDCommandCostExpenseMoney(NativeCost(out), static_cast<ExpensesType>(expense), Money(amount)); }
static void CostErrorParam(OpenTTDCommandCost *out, uint32_t message, uint64_t parameter) noexcept { *NativeCost(out) = CommandCostWithParam(message, parameter); }
static void CostErrorExtra(OpenTTDCommandCost *out, uint32_t message, uint32_t extra_message) noexcept { *NativeCost(out) = CommandCost(message, extra_message); }
static void CostAdd(OpenTTDCommandCost *out, OpenTTDCommandCost *item) noexcept { NativeCost(out)->AddCost(std::move(*NativeCost(item))); }
static void CostMove(OpenTTDCommandCost *out, OpenTTDCommandCost *item) noexcept { *NativeCost(out) = std::move(*NativeCost(item)); }
static void CostAmount(OpenTTDCommandCost *out, int64_t amount) noexcept { NativeCost(out)->AddCost(Money(amount)); }
static bool CostSuccess(const OpenTTDCommandCost *cost) noexcept { return OpenTTDCommandCostSuccess(NativeCost(cost)); }
static uint32_t CostErrorMessage(const OpenTTDCommandCost *cost) noexcept { return NativeCost(cost)->GetErrorMessage(); }
static int64_t CostMoney(const OpenTTDCommandCost *cost) noexcept { return NativeCost(cost)->GetCost(); }
static ExpensesType CostExpense(const OpenTTDCommandCost *cost) noexcept { return NativeCost(cost)->GetExpensesType(); }
static void CostMakeError(OpenTTDCommandCost *cost, uint32_t message) noexcept { NativeCost(cost)->MakeError(message); }
static void CostSetEncodedMessage(OpenTTDCommandCost *cost, OpenTTDByteSpan message) noexcept { NativeCost(cost)->SetEncodedMessage(RustEncodedString(message)); }
static void CostEncodeOwnedBy(OpenTTDCommandCost *out, uint8_t owner, uint32_t tile) noexcept { RustEncodeOwnedBy(*NativeCost(out), Owner(owner), TileIndex(tile)); }
static void CostErrorOwner(OpenTTDCommandCost *out, uint8_t owner) noexcept { NativeCost(out)->SetErrorOwner(Owner(owner)); }
const OpenTTDCommandCostServices &GetRustCommandCostServices() noexcept
{
	static const OpenTTDCommandCostServices services{
		.add = CostAdd,
		.amount = CostAmount,
		.construct = CostConstruct,
		.destroy = CostDestroy,
		.encode_owned_by = CostEncodeOwnedBy,
		.error = CostError,
		.error_extra = CostErrorExtra,
		.error_message = CostErrorMessage,
		.error_owner = CostErrorOwner,
		.error_param = CostErrorParam,
		.expense = CostExpense,
		.expense_money = CostExpenseMoney,
		.make_error = CostMakeError,
		.money = CostMoney,
		.move = CostMove,
		.set_encoded_message = CostSetEncodedMessage,
		.success = CostSuccess,
		.zero = CostZero,
	};
	return services;
}

/* Command lifecycle leaves: input and presentation only. None reenters a command;
 * allocation or error-formatting failure terminates under noexcept. */
static bool CommandShiftPressed() noexcept { return _shift_pressed; }
static void CommandErrorMessage(OpenTTDByteSpan summary_msg, int32_t x, int32_t y, const OpenTTDCommandCost *res) noexcept
{
	ShowErrorMessage(RustEncodedString(summary_msg), x, y, *const_cast<CommandCost *>(NativeCost(res)));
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
		.shift_pressed = CommandShiftPressed,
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
