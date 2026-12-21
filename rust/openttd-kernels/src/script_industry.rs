/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all industry related functions (`script/api/script_industry.cpp`): the
//! validity query the news wrapper uses.

use crate::industry_type::IndustryID;
use crate::script_host::{self, Services};

/// `ScriptIndustry::IsValidIndustry`: checks whether the given industry index is valid.
pub(crate) fn is_valid_industry(s: &Services, industry_id: IndustryID) -> bool {
    let objectives = (script_host::company_services(s).objectives)();
    (objectives.industry_valid)(u32::from(industry_id.base()))
}
