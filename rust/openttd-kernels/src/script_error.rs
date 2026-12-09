/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query errors (`script_error.hpp`): the error codes Rust records and the
//! precondition helpers the script API bodies use.
//!
//! Each `Enforce*` macro of the original records an error and returns from its caller when
//! the condition fails. Here each is a function that records the error the same way and
//! returns the condition, and the caller returns when it is false.

use crate::script_companymode;
use crate::script_host;
use crate::script_types::ScriptErrorType;
use crate::services::Services;

/// `ScriptError::ErrorMessages`: all general related error messages.
impl ScriptErrorType {
    /// Initial error value.
    pub const ERR_NONE: Self = Self(0);
    /// If a precondition is not met.
    pub const ERR_PRECONDITION_FAILED: Self = Self(2);
    /// The company you use is invalid.
    pub const ERR_PRECONDITION_INVALID_COMPANY: Self = Self(4);
}

/// `EnforcePrecondition`: helper to write precondition enforcers for the script API in an
/// abbreviated manner.
pub(crate) fn enforce_precondition(condition: bool) -> bool {
    enforce_precondition_custom_error(condition, ScriptErrorType::ERR_PRECONDITION_FAILED)
}

/// `EnforcePreconditionCustomError`: helper to write precondition enforcers for the script API
/// in an abbreviated manner.
pub(crate) fn enforce_precondition_custom_error(
    condition: bool,
    error_code: ScriptErrorType,
) -> bool {
    if !condition {
        script_host::set_last_error(error_code);
    }
    condition
}

/// `EnforceDeityOrCompanyModeValid`: helper to enforce the precondition that the company mode
/// is valid or that we are a deity.
pub(crate) fn enforce_deity_or_company_mode_valid(shared: &Services) -> bool {
    enforce_precondition_custom_error(
        script_companymode::is_deity() || script_companymode::is_valid(shared),
        ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY,
    )
}

/// Raw adapter of [`ScriptErrorType::ERR_PRECONDITION_FAILED`] for the files no pass has
/// finished yet.
pub(crate) const ERR_PRECONDITION_FAILED_RAW: u32 = ScriptErrorType::ERR_PRECONDITION_FAILED.0;
/// Raw adapter of [`ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY`] for the files no pass
/// has finished yet.
pub(crate) const ERR_PRECONDITION_INVALID_COMPANY_RAW: u32 =
    ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY.0;

/// Raw adapter of [`enforce_precondition_custom_error`] for the files no pass has finished
/// yet.
pub(crate) fn enforce_precondition_custom_error_raw(condition: bool, error_code: u32) -> bool {
    enforce_precondition_custom_error(condition, ScriptErrorType(error_code))
}
