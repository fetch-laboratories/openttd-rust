/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all the engines (`script_enginelist.cpp`): the `ScriptEngineList` constructor. The
//! native constructor passes the list it is building, which no other reference reaches during
//! the call.

use crate::engine_capabilities::iterate_type;
use crate::script_companymode;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::vehicle_type::VehicleType;

/// `ScriptEngineList::ScriptEngineList`: create a list of engines based on a vehicle type.
pub(crate) fn script_engine_list(s: &Services, vehicle_type: VehicleType, list: &mut List) {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return;
    }
    let is_deity = script_companymode::is_deity();
    let owner = script_host::get_company();
    for e in iterate_type(script_host::engines(s).capabilities, vehicle_type) {
        if is_deity || e.company_avail().test(owner) {
            list.add_item(i64::from(e.index().base()), 0);
        }
    }
}

/// [`script_engine_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_engine_list(
    s: &Services,
    list: *mut List,
    vehicle_type: u8,
) {
    // SAFETY: The caller's contract.
    script_engine_list(s, VehicleType::from_underlying(vehicle_type), unsafe {
        &mut *list
    });
}
