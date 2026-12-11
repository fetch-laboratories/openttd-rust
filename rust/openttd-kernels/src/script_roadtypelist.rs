/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all available roadtypes (`script_roadtypelist.cpp`): the `ScriptRoadTypeList`
//! constructor. The module contract is `script_tile.rs`'s; the native constructor passes the
//! list it is building, which no other reference reaches during the call.

use crate::road_type::RoadType;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_road::RoadTramTypes;

/// `ScriptRoadTypeList::ScriptRoadTypeList`: creates a list of road types of the given
/// road/tram kinds the company may use.
pub(crate) fn script_road_type_list(
    shared: &crate::services::Services,
    list: &mut List,
    rtts: RoadTramTypes,
) {
    if !enforce_deity_or_company_mode_valid(shared) {
        return;
    }
    let owner = script_host::get_company();
    for rt in RoadType::range(RoadType::ROADTYPE_BEGIN, RoadType::ROADTYPE_END) {
        if !crate::bitmath_func::has_bit(
            rtts.to_underlying(),
            u8::from(crate::road::availability::get_road_tram_type(rt).to_underlying()),
        ) {
            continue;
        }
        if crate::road::availability::has_road_type_avail(
            crate::type_availability::services(shared),
            owner,
            rt,
        ) {
            list.add_item(i64::from(rt.to_underlying()), 0);
        }
    }
}

/// `ScriptRoadTypeList::ScriptRoadTypeList`'s shim for the native constructor.
/// # Safety
/// `owner` is the live list of the constructing object.
#[allow(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_road_type_list(
    s: &Services,
    owner: *mut List,
    rtts: RoadTramTypes,
) {
    // SAFETY: caller contract.
    script_road_type_list(s.command.shared, unsafe { &mut *owner }, rtts);
}
