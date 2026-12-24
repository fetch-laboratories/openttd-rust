/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_company.cpp Implementation of ScriptCompany. */

#include "../../stdafx.h"
#include "script_company.hpp"
#include "../../strings_func.h"
#include "../../string_func.h"
#include "../../company_cmd.h"
#include "../../misc_cmd.h"
#include "../../object_cmd.h"
#include "../../settings_cmd.h"

#include "table/strings.h"

#include "../../safeguards.h"

/* static */ bool ScriptCompany::SetName(Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_RENAME_COMPANY>(nullptr, &openttd_rust_script_company_set_name, &counter.input);
}

/* static */ std::optional<std::string> ScriptCompany::GetName(ScriptCompany::CompanyID company)
{
	company = ResolveCompanyID(company);
	if (company == ScriptCompany::COMPANY_INVALID) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_COMPANY_NAME, ScriptCompany::FromScriptCompanyID(company)), {});
}

/* static */ bool ScriptCompany::SetPresidentName(Text *name)
{
	ScriptTextHolder counter(name);
	return ScriptObject::DoPlanned<CMD_RENAME_PRESIDENT>(nullptr, &openttd_rust_script_company_set_president_name, &counter.input);
}

/* static */ std::optional<std::string> ScriptCompany::GetPresidentName(ScriptCompany::CompanyID company)
{
	company = ResolveCompanyID(company);
	if (company == ScriptCompany::COMPANY_INVALID) return std::nullopt;

	return ::StrMakeValid(::GetString(STR_PRESIDENT_NAME, ScriptCompany::FromScriptCompanyID(company)), {});
}

/* static */ bool ScriptCompany::SetPresidentGender(Gender gender)
{
	return ScriptObject::DoPlanned<CMD_SET_COMPANY_MANAGER_FACE>(nullptr, &openttd_rust_script_company_set_president_gender, static_cast<int32_t>(gender));
}

/* static */ bool ScriptCompany::SetMaxLoanAmountForCompany(ScriptCompany::CompanyID company, Money amount)
{
	return ScriptObject::DoPlanned<CMD_SET_COMPANY_MAX_LOAN>(nullptr, &openttd_rust_script_company_set_max_loan, static_cast<int32_t>(company), amount.base());
}

/* static */ bool ScriptCompany::ResetMaxLoanAmountForCompany(ScriptCompany::CompanyID company)
{
	return ScriptObject::DoPlanned<CMD_SET_COMPANY_MAX_LOAN>(nullptr, &openttd_rust_script_company_reset_max_loan, static_cast<int32_t>(company));
}

/* static */ bool ScriptCompany::SetLoanAmount(Money loan)
{
	OpenTTDScriptCommandPlan plan{};
	uint8_t command = openttd_rust_script_company_set_loan_amount(&plan, &GetRustScriptHostServices(), loan.base());
	if (command == 1) return ScriptObject::DoPlanned<CMD_INCREASE_LOAN>(nullptr, plan);
	if (command == 2) return ScriptObject::DoPlanned<CMD_DECREASE_LOAN>(nullptr, plan);

	return command != 0;
}

/* static */ bool ScriptCompany::SetMinimumLoanAmount(Money loan)
{
	int64_t rounded = loan.base();
	if (openttd_rust_script_company_minimum_loan_amount(&GetRustScriptHostServices(), &rounded) == 0) return false;

	SetLoanAmount(rounded);

	return GetLoanAmount() == Money(rounded);
}

/* static */ bool ScriptCompany::ChangeBankBalance(ScriptCompany::CompanyID company, Money delta, ExpensesType expenses_type, TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_CHANGE_BANK_BALANCE>(nullptr, &openttd_rust_script_company_change_bank_balance, static_cast<int32_t>(company), delta.base(), static_cast<uint8_t>(expenses_type), tile.base());
}

/* static */ bool ScriptCompany::BuildCompanyHQ(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_BUILD_OBJECT>(nullptr, &openttd_rust_script_company_build_hq, tile.base());
}

/* static */ bool ScriptCompany::SetAutoRenewStatus(bool autorenew)
{
	return ScriptObject::DoPlanned<CMD_CHANGE_COMPANY_SETTING>(nullptr, &openttd_rust_script_company_set_auto_renew_status, autorenew);
}

/* static */ bool ScriptCompany::SetAutoRenewMonths(SQInteger months)
{
	return ScriptObject::DoPlanned<CMD_CHANGE_COMPANY_SETTING>(nullptr, &openttd_rust_script_company_set_auto_renew_months, months);
}

/* static */ bool ScriptCompany::SetAutoRenewMoney(Money money)
{
	return ScriptObject::DoPlanned<CMD_CHANGE_COMPANY_SETTING>(nullptr, &openttd_rust_script_company_set_auto_renew_money, money.base());
}

/* static */ bool ScriptCompany::SetPrimaryLiveryColour(LiveryScheme scheme, Colours colour)
{
	return ScriptObject::DoPlanned<CMD_SET_COMPANY_COLOUR>(nullptr, &openttd_rust_script_company_set_primary_livery_colour, static_cast<int32_t>(scheme), static_cast<uint32_t>(colour));
}

/* static */ bool ScriptCompany::SetSecondaryLiveryColour(LiveryScheme scheme, Colours colour)
{
	return ScriptObject::DoPlanned<CMD_SET_COMPANY_COLOUR>(nullptr, &openttd_rust_script_company_set_secondary_livery_colour, static_cast<int32_t>(scheme), static_cast<uint32_t>(colour));
}
