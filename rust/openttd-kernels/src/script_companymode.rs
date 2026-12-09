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
    (shared.company_valid)(script_host::get_company().0)
}

/// `ScriptCompanyMode::IsDeity`: check whether the company mode is not active, i.e. whether
/// the script is executing commands as deity.
pub(crate) fn is_deity() -> bool {
    script_host::get_company() == Owner::DEITY
}

/// Raw adapter of [`is_valid`] over the script host's table, for the files no pass has
/// finished yet.
pub(crate) fn company_mode_valid_raw(s: &script_host::Services) -> bool {
    is_valid(s.command.shared)
}

/// Raw adapter of `ScriptCompanyMode::IsDeity() || ScriptCompanyMode::IsValid()` over the
/// script host's table, for the files no pass has finished yet.
pub(crate) fn deity_or_company_mode_valid_raw(s: &script_host::Services) -> bool {
    is_deity() || is_valid(s.command.shared)
}
