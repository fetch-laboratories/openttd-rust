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
//!
//! The two maps are process-wide statics that the generated registration fills at startup
//! and the script API reads under the game-state mutex. The message map holds the views the
//! registration passes, which are static string literals.

use std::collections::BTreeMap;

use crate::game_state::GameState;
use crate::script_companymode;
use crate::script_host;
use crate::script_types::ScriptErrorType;
use crate::services::{ByteSpan, Services};
use crate::services_assert::native_assert;
use crate::strings_func::{get_string_index, get_string_tab};
use crate::strings_type::{StringID, StringTab};

/// `ScriptError::ErrorMessages`: all general related error messages.
impl ScriptErrorType {
    /// Initial error value.
    pub const ERR_NONE: Self = Self::from_base(0);
    /// If an error occurred and the error wasn't mapped.
    pub const ERR_UNKNOWN: Self = Self::from_base(1);
    /// If a precondition is not met.
    pub const ERR_PRECONDITION_FAILED: Self = Self::from_base(2);
    /// A string supplied was too long.
    pub const ERR_PRECONDITION_STRING_TOO_LONG: Self = Self::from_base(3);
    /// The company you use is invalid.
    pub const ERR_PRECONDITION_INVALID_COMPANY: Self = Self::from_base(4);
    /// An error returned by a `NewGRF`. No possibility to get the exact error in an script
    /// readable format.
    pub const ERR_NEWGRF_SUPPLIED_ERROR: Self = Self::from_base(5);
    /// The name given is not unique for the object type.
    pub const ERR_NAME_IS_NOT_UNIQUE: Self = Self::from_base(0x106);
}

/// `ScriptError::ErrorCategories`: error messages related to building / maintaining vehicles.
pub(crate) const ERR_CAT_VEHICLE: u32 = 2;
/// `ScriptError::ERR_CAT_BIT_SIZE`: the number of bits an error message's index takes below its
/// category.
pub(crate) const ERR_CAT_BIT_SIZE: u32 = 8;

/// `ScriptError`'s maps.
struct Maps {
    /// `error_map`: the mapping between error (internal `OpenTTD`) `StringID` to the script
    /// error type.
    error_map: BTreeMap<StringID, ScriptErrorType>,
    /// `error_map_string`: the mapping between error type and textual representation.
    error_map_string: BTreeMap<ScriptErrorType, ByteSpan>,
}

/// The maps; the module's contract.
static MAPS: GameState<Maps> = GameState::new(Maps {
    error_map: BTreeMap::new(),
    error_map_string: BTreeMap::new(),
});

/// The maps.
///
/// # Safety
/// The module's contract: the borrow ends within the entry.
#[expect(unsafe_code, reason = "the process-wide maps")]
unsafe fn maps() -> &'static mut Maps {
    // SAFETY: The caller's contract.
    unsafe { &mut *MAPS.get() }
}

/// `ScriptError::StringToError`: convert a `StringID` to the script error type.
#[expect(unsafe_code, reason = "the process-wide maps")]
pub(crate) fn string_to_error(internal_string_id: StringID) -> ScriptErrorType {
    let index = get_string_index(internal_string_id);
    let tab = get_string_tab(internal_string_id);
    if tab == StringTab::TEXT_TAB_NEWGRF_START || tab == StringTab::TEXT_TAB_GAMESCRIPT_START {
        return ScriptErrorType::ERR_NEWGRF_SUPPLIED_ERROR; // NewGRF strings.
    }
    // `TEXT_TAB_SPECIAL` falls through to `TEXT_TAB_TOWN`'s test.
    if (tab == StringTab::TEXT_TAB_SPECIAL && index >= 0xE4) // Player name
        || (tab == StringTab::TEXT_TAB_TOWN && index >= 0xC0)
    // Town name
    {
        /* These strings are 'random' and have no meaning.
         * They actually shouldn't even be returned as error messages. */
        return ScriptErrorType::ERR_UNKNOWN;
    }

    // SAFETY: The module's contract; the borrow ends with the lookup.
    unsafe { maps() }
        .error_map
        .get(&internal_string_id)
        .copied()
        .unwrap_or(ScriptErrorType::ERR_UNKNOWN)
}

/// `ScriptError::RegisterErrorMap`: map an internal `OpenTTD` error message to its script
/// error type.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide maps")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_error_register_map(
    internal_string_id: StringID,
    ai_error_msg: ScriptErrorType,
) {
    // SAFETY: The module's contract; the borrow ends with the insertion.
    unsafe { maps() }
        .error_map
        .insert(internal_string_id, ai_error_msg);
}

/// `ScriptError::RegisterErrorMapString`: map an error type to its textual representation,
/// a view the map keeps.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide maps")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_error_register_map_string(
    ai_error_msg: ScriptErrorType,
    message: ByteSpan,
) {
    // SAFETY: The module's contract; the borrow ends with the insertion.
    unsafe { maps() }
        .error_map_string
        .insert(ai_error_msg, message);
}

/// `ScriptError::GetLastErrorString`'s lookup: the textual representation of the last error.
#[expect(unsafe_code, reason = "the exported symbol and the process-wide maps")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_error_last_string() -> ByteSpan {
    let error = script_host::get_last_error();
    // SAFETY: The module's contract; the borrow ends with the lookup.
    let found = unsafe { maps() }.error_map_string.get(&error).copied();
    native_assert!(found.is_some());
    found.unwrap_or(ByteSpan::EMPTY)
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

/// `EnforceCompanyModeValid`: helper to enforce the precondition that the company mode is
/// valid.
pub(crate) fn enforce_company_mode_valid(shared: &Services) -> bool {
    enforce_precondition_custom_error(
        script_companymode::is_valid(shared),
        ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY,
    )
}

/// `EnforceDeityMode`: helper to enforce the precondition that we are in a deity mode.
pub(crate) fn enforce_deity_mode() -> bool {
    enforce_precondition_custom_error(
        script_companymode::is_deity(),
        ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY,
    )
}

/// `EnforcePreconditionEncodedText`: helper to enforce the precondition that the encoded text
/// is not empty.
pub(crate) fn enforce_precondition_encoded_text(string: &[u8]) -> bool {
    enforce_precondition(!string.is_empty())
}

/// `EnforceDeityOrCompanyModeValid`: helper to enforce the precondition that the company mode
/// is valid or that we are a deity.
pub(crate) fn enforce_deity_or_company_mode_valid(shared: &Services) -> bool {
    enforce_precondition_custom_error(
        script_companymode::is_deity() || script_companymode::is_valid(shared),
        ScriptErrorType::ERR_PRECONDITION_INVALID_COMPANY,
    )
}

#[cfg(test)]
mod tests {
    //! `ScriptError::StringToError` against `script_error.cpp`.

    use super::*;
    use crate::strings_type::TAB_SIZE_BITS;

    /// The `StringID` of `index` in `tab`.
    fn id(tab: StringTab, index: u32) -> StringID {
        StringID::from_base((u32::from(tab.to_underlying()) << TAB_SIZE_BITS) + index)
    }

    /// Test 1: `NewGRF` and Game Script strings are the `NewGRF` error; a player name (the special
    /// tab from 0xE4) and a town name (the town tab from 0xC0) are unknown; below the bounds
    /// and elsewhere the map decides, unknown when unmapped.
    #[test]
    fn string_to_error_maps_tabs_then_the_registered_ids() {
        let _lock = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mapped = ScriptErrorType::from_base(0x101);
        for registered in [
            id(StringTab::TEXT_TAB_SPECIAL, 0xE3),
            id(StringTab::TEXT_TAB_SPECIAL, 0xE4),
            id(StringTab::TEXT_TAB_TOWN, 0xBF),
            id(StringTab::TEXT_TAB_TOWN, 0xC0),
            id(StringTab::from_underlying(0), 0x123),
            id(StringTab::TEXT_TAB_NEWGRF_START, 5),
        ] {
            openttd_rust_script_error_register_map(registered, mapped);
        }
        let cases = [
            (
                id(StringTab::TEXT_TAB_NEWGRF_START, 5),
                ScriptErrorType::ERR_NEWGRF_SUPPLIED_ERROR,
            ),
            (
                id(StringTab::TEXT_TAB_GAMESCRIPT_START, 7),
                ScriptErrorType::ERR_NEWGRF_SUPPLIED_ERROR,
            ),
            (id(StringTab::TEXT_TAB_SPECIAL, 0xE3), mapped),
            (
                id(StringTab::TEXT_TAB_SPECIAL, 0xE4),
                ScriptErrorType::ERR_UNKNOWN,
            ),
            (id(StringTab::TEXT_TAB_TOWN, 0xBF), mapped),
            (
                id(StringTab::TEXT_TAB_TOWN, 0xC0),
                ScriptErrorType::ERR_UNKNOWN,
            ),
            (id(StringTab::from_underlying(0), 0x123), mapped),
            (
                id(StringTab::from_underlying(0), 0x124),
                ScriptErrorType::ERR_UNKNOWN,
            ),
        ];
        for (string, expected) in cases {
            assert_eq!(string_to_error(string), expected, "{:#x}", string.base());
        }
    }
}
