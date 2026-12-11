/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query a company's financials and statistics or build company related
//! buildings (`script_company.cpp`): the conversions between the script's and the game's
//! company.

use crate::services::Services;

/// `ScriptCompany::CompanyID`: different constants related to `CompanyID`. The field is
/// crate-visible only, so that the ABI generator, which resolves wrappers by name, keeps the
/// game's `CompanyID` for that name.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanyID(pub(crate) i32);
crate::enum_type::impl_underlying!(CompanyID, i32);
impl CompanyID {
    /// An invalid company.
    pub const COMPANY_INVALID: Self = Self(-1);
    /// Constant that gets resolved to the correct company index for your company.
    pub const COMPANY_SELF: Self = Self(254);
    /// Constant indicating that player is spectating (gets resolved to `COMPANY_INVALID`).
    pub const COMPANY_SPECTATOR: Self = Self(255);
}

/// `ScriptCompany::FromScriptCompanyID`: internal helper to convert from the script's company
/// to the game's internal company.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptCompany::FromScriptCompanyID's static_cast<::CompanyID>(company)"
)]
pub(crate) fn from_script_company_id(company: CompanyID) -> crate::company_type::CompanyID {
    /* If this assert gets triggered, then ScriptCompany::ResolveCompanyID needed to be called before. */
    crate::services_assert::native_check(
        company != CompanyID::COMPANY_SELF && company != CompanyID::COMPANY_SPECTATOR,
    );

    if company == CompanyID::COMPANY_INVALID {
        return crate::company_type::CompanyID::INVALID;
    }
    crate::company_type::CompanyID::from_base(company.0 as u8)
}

/// `ScriptCompany::ToScriptCompanyID`: internal helper to convert from the game's internal
/// company to the script's company.
pub(crate) fn to_script_company_id(company: crate::company_type::CompanyID) -> CompanyID {
    if company == crate::company_type::CompanyID::INVALID {
        return CompanyID::COMPANY_INVALID;
    }
    CompanyID(i32::from(company.base()))
}

/// `ScriptCompany::ResolveCompanyID`: resolved the given company index to the correct index
/// for the company. If the company index was `COMPANY_SELF` it will be resolved to the index
/// of your company. If the company with the given index does not exist it will return
/// `COMPANY_INVALID`. `_current_company` is read here, not the script's company mode.
pub(crate) fn resolve_company_id(shared: &Services, company: CompanyID) -> CompanyID {
    if company == CompanyID::COMPANY_SELF {
        let current = crate::company_type::CompanyID::from_base((shared.current_company)());
        if !(shared.company_valid)(current.base()) {
            return CompanyID::COMPANY_INVALID;
        }
        return to_script_company_id(current);
    }

    if (shared.company_valid)(from_script_company_id(company).base()) {
        company
    } else {
        CompanyID::COMPANY_INVALID
    }
}
