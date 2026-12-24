/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all the cargoes (`script_cargolist.cpp`): the constructors of `ScriptCargoList` and its
//! variants. A native constructor passes the list it is building, which no other reference
//! reaches during the call.

use crate::base_station_base::{self, Station};
use crate::cargo_type::{CargoType, is_valid_cargo_type};
use crate::cargotype;
use crate::industry::{INDUSTRY_POOL, for_each_cargo_accepted, for_each_cargo_produced};
use crate::industry_type::IndustryID;
use crate::script_host::Services;
use crate::script_industry::is_valid_industry;
use crate::script_list::List;
use crate::script_station::is_valid_station;
use crate::station_base::{GoodsEntry, goods_entry};
use crate::station_type::StationID;

/// `list->AddItem(cargo)`.
fn add_cargo(list: &mut List, cargo: CargoType) {
    list.add_item(i64::from(cargo.base()), 0);
}

/// `ScriptCargoList::ScriptCargoList`: creates a list of cargoes that are currently available.
pub(crate) fn script_cargo_list(list: &mut List) {
    for cs in cargotype::iterate() {
        add_cargo(list, cs.index());
    }
}

/// `ScriptCargoList_IndustryAccepting::ScriptCargoList_IndustryAccepting`: creates a list of
/// cargoes that the given industry accepts.
pub(crate) fn script_cargo_list_industry_accepting(industry_id: IndustryID, list: &mut List) {
    if !is_valid_industry(industry_id) {
        return;
    }

    for_each_cargo_accepted(INDUSTRY_POOL.get(industry_id), |cargo| {
        if is_valid_cargo_type(cargo) {
            add_cargo(list, cargo);
        }
    });
}

/// `ScriptCargoList_IndustryProducing::ScriptCargoList_IndustryProducing`: creates a list of
/// cargoes that the given industry can produce.
pub(crate) fn script_cargo_list_industry_producing(industry_id: IndustryID, list: &mut List) {
    if !is_valid_industry(industry_id) {
        return;
    }

    for_each_cargo_produced(INDUSTRY_POOL.get(industry_id), |cargo| {
        if is_valid_cargo_type(cargo) {
            add_cargo(list, cargo);
        }
    });
}

/// `ScriptCargoList_StationAccepting::ScriptCargoList_StationAccepting`: creates a list of
/// cargoes that the given station accepts.
pub(crate) fn script_cargo_list_station_accepting(
    s: &Services,
    station_id: StationID,
    list: &mut List,
) {
    let shared = s.command.shared;
    if !is_valid_station(shared, station_id) {
        return;
    }

    let st = Station::get(shared, station_id);
    for cargo in 0..CargoType::NUM_CARGO.base() {
        let cargo = CargoType::from_base(cargo);
        if GoodsEntry::status(base_station_base::goods(st, cargo))
            .test(goods_entry::State::Acceptance)
        {
            add_cargo(list, cargo);
        }
    }
}

/// [`script_cargo_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_cargo_list(list: *mut List) {
    // SAFETY: The caller's contract.
    script_cargo_list(unsafe { &mut *list });
}

/// [`script_cargo_list_industry_accepting`] for the native constructor.
///
/// # Safety
/// As [`openttd_rust_script_cargo_list`].
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_cargo_list_industry_accepting(
    list: *mut List,
    industry_id: u16,
) {
    // SAFETY: The caller's contract.
    script_cargo_list_industry_accepting(IndustryID::from_base(industry_id), unsafe { &mut *list });
}

/// [`script_cargo_list_industry_producing`] for the native constructor.
///
/// # Safety
/// As [`openttd_rust_script_cargo_list`].
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_cargo_list_industry_producing(
    list: *mut List,
    industry_id: u16,
) {
    // SAFETY: The caller's contract.
    script_cargo_list_industry_producing(IndustryID::from_base(industry_id), unsafe { &mut *list });
}

/// [`script_cargo_list_station_accepting`] for the native constructor.
///
/// # Safety
/// As [`openttd_rust_script_cargo_list`].
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_cargo_list_station_accepting(
    s: &Services,
    list: *mut List,
    station_id: u16,
) {
    // SAFETY: The caller's contract.
    script_cargo_list_station_accepting(s, StationID::from_base(station_id), unsafe { &mut *list });
}
