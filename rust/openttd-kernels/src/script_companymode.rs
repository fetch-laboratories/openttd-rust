/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Switch the company (`script_companymode.cpp`): the company-mode checks.

use crate::company_type::Owner;
use crate::script_host;
use crate::services::Services;

/// `ScriptCompanyMode::IsValid`: check whether a company mode is valid. In other words, are
/// commands being executed under some company and does the company still exist?
pub(crate) fn is_valid(shared: &Services) -> bool {
    crate::company_base::is_valid_id(
        shared,
        crate::company_type::CompanyID::from_base(script_host::get_company().base()),
    )
}

/// `ScriptCompanyMode::IsDeity`: check whether the company mode is not active, i.e. whether
/// the script is executing commands as deity.
pub(crate) fn is_deity() -> bool {
    script_host::get_company() == Owner::OWNER_DEITY
}
