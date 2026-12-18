/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query industry types (`script_industrytype.cpp`): the special industry types
//! and the industry type validity predicate the script API bodies call.

use crate::industry_type::IndustryType;
use crate::industrytype::get_industry_spec;

/// `ScriptIndustryType::SpecialIndustryType::INDUSTRYTYPE_UNKNOWN`: unknown/unspecific
/// industrytype. (Usable for `ScriptRail::BuildNewGRFRailStation()`)
pub(crate) const INDUSTRYTYPE_UNKNOWN: IndustryType = IndustryType::from_base(0xFE);
/// `ScriptIndustryType::SpecialIndustryType::INDUSTRYTYPE_TOWN`: no industry, but town.
/// (Usable for `ScriptRail::BuildNewGRFRailStation()`)
pub(crate) const INDUSTRYTYPE_TOWN: IndustryType = IndustryType::from_base(0xFF);

/// `ScriptIndustryType::IsValidIndustryType`: checks whether the given industry-type is valid.
#[expect(unsafe_code, reason = "reads the process-wide industry specification")]
pub(crate) fn is_valid_industry_type(industry_type: IndustryType) -> bool {
    if industry_type >= IndustryType::NUM_INDUSTRYTYPES {
        return false;
    }

    // SAFETY: `GetIndustrySpec` returns an element of the process-wide `_industry_specs`; the
    // read ends here.
    unsafe { (*get_industry_spec(industry_type)).enabled }
}

/// [`is_valid_industry_type`] for the native `ScriptIndustryType::IsValidIndustryType` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_industrytype_is_valid_industry_type(industry_type: u8) -> u8 {
    u8::from(is_valid_industry_type(IndustryType::from_base(
        industry_type,
    )))
}
