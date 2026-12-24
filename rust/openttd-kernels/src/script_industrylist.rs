/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all the industries (`script/api/script_industrylist.cpp`): the constructors that take a
//! cargo. `ScriptIndustryList`'s runs a script's filter and stays in C++. Industries are read in
//! place in their pool under the game-state mutex; the native constructor passes the list it is
//! building, which no other reference reaches during the call.

use crate::cargo_type::CargoType;
use crate::industry::{INDUSTRY_POOL, get_cargo_accepted, get_cargo_produced, industry_index};
use crate::script_list::List;

/// `ScriptIndustryList_CargoAccepting::ScriptIndustryList_CargoAccepting`: the industries that
/// accept the cargo.
#[expect(unsafe_code, reason = "looks the cargo up in each live industry")]
pub(crate) fn script_industry_list_cargo_accepting(list: &mut List, cargo_type: CargoType) {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: The module's contract: a live industry.
        if unsafe { get_cargo_accepted(i, cargo_type) }.is_some() {
            list.add_item(i64::from(industry_index(i).base()), 0);
        }
    }
}

/// `ScriptIndustryList_CargoProducing::ScriptIndustryList_CargoProducing`: the industries that
/// can produce the cargo.
#[expect(unsafe_code, reason = "looks the cargo up in each live industry")]
pub(crate) fn script_industry_list_cargo_producing(list: &mut List, cargo_type: CargoType) {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: The module's contract: a live industry.
        if unsafe { get_cargo_produced(i, cargo_type) }.is_some() {
            list.add_item(i64::from(industry_index(i).base()), 0);
        }
    }
}

/// `ScriptIndustryList_CargoAccepting::ScriptIndustryList_CargoAccepting`'s shim for the native constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industry_list_cargo_accepting(
    owner: *mut List,
    cargo_type: CargoType,
) {
    // SAFETY: This function's contract.
    script_industry_list_cargo_accepting(unsafe { &mut *owner }, cargo_type);
}

/// `ScriptIndustryList_CargoProducing::ScriptIndustryList_CargoProducing`'s shim for the native constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_industry_list_cargo_producing(
    owner: *mut List,
    cargo_type: CargoType,
) {
    // SAFETY: This function's contract.
    script_industry_list_cargo_producing(unsafe { &mut *owner }, cargo_type);
}
