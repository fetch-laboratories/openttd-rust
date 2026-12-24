/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all the industries (`script/api/script_industrylist.cpp`): the constructors that take a
//! cargo. `ScriptIndustryList`'s runs a script's filter and stays in C++. Industries are read in
//! place in their pool under the game-state mutex; the native constructor passes the list it is
//! building, which no other reference reaches during the call.

use crate::cargo_type::CargoType;
use crate::industry::{INDUSTRY_POOL, accepts_cargo, industry_index, produces_cargo};
use crate::script_list::List;

/// `ScriptIndustryList_CargoAccepting::ScriptIndustryList_CargoAccepting`: the industries that
/// accept the cargo.
#[expect(unsafe_code, reason = "looks the cargo up in each live industry")]
pub(crate) fn script_industry_list_cargo_accepting(list: &mut List, cargo_type: CargoType) {
    for i in INDUSTRY_POOL.iter() {
        // SAFETY: The module's contract: a live industry.
        if unsafe { accepts_cargo(i, cargo_type) } {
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
        if unsafe { produces_cargo(i, cargo_type) } {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industry::record::fixture::TestIndustries;
    use crate::industry::{AcceptedCargo, ProducedCargo};

    /// `Industry::IsCargoAccepted(cargo)` and `IsCargoProduced(cargo)` compare the slots
    /// alone, so the invalid cargo lists the industries that have an empty slot.
    #[test]
    fn cargo_lists_match_empty_slots_for_the_invalid_cargo() {
        let _guard = crate::town::tests::GLOBAL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let industries = TestIndustries::new();
        let coal = CargoType::from_base(1);
        for (index, accepted, produced) in [
            (2, CargoType::INVALID_CARGO, coal),
            (4, coal, CargoType::INVALID_CARGO),
        ] {
            industries.add_at(index, |i| {
                i.accepted.push(AcceptedCargo::new(accepted));
                i.produced.push(ProducedCargo::new(produced));
            });
        }
        let held = |fill: fn(&mut List, CargoType), cargo| {
            let mut list = List::default();
            fill(&mut list, cargo);
            [list.has_item(2), list.has_item(4)]
        };
        let (accepting, producing) = (
            script_industry_list_cargo_accepting,
            script_industry_list_cargo_producing,
        );
        assert_eq!(held(accepting, CargoType::INVALID_CARGO), [true, false]);
        assert_eq!(held(accepting, coal), [false, true]);
        assert_eq!(held(producing, CargoType::INVALID_CARGO), [false, true]);
        assert_eq!(held(producing, coal), [true, false]);
    }
}
