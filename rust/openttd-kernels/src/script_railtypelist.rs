/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all available railtypes (`script_railtypelist.cpp`): the `ScriptRailTypeList`
//! constructor. The module contract is `script_tile.rs`'s; the native constructor passes the
//! list it is building, which no other reference reaches during the call.

use crate::rail_type::RailType;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host::{self, Services};
use crate::script_list::List;

/// `ScriptRailTypeList::ScriptRailTypeList`: creates a list of rail types the company may use.
pub(crate) fn script_rail_type_list(shared: &crate::services::Services, list: &mut List) {
    if !enforce_deity_or_company_mode_valid(shared) {
        return;
    }
    let is_deity = crate::script_companymode::is_deity();
    let owner = script_host::get_company();
    for rt in RailType::range(RailType::RAILTYPE_BEGIN, RailType::RAILTYPE_END) {
        if is_deity
            || crate::rail::has_rail_type_avail(
                crate::type_availability::services(shared),
                owner,
                rt,
            )
        {
            list.add_item(i64::from(rt.to_underlying()), 0);
        }
    }
}

/// `ScriptRailTypeList::ScriptRailTypeList`'s shim for the native constructor.
/// # Safety
/// `owner` is the live list of the constructing object.
#[allow(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_rail_type_list(s: &Services, owner: *mut List) {
    // SAFETY: caller contract.
    script_rail_type_list(s.command.shared, unsafe { &mut *owner });
}
