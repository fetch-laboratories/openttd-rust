/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! List all the towns and town effects (`script/api/script_townlist.cpp`): the
//! `ScriptTownEffectList` constructor. `ScriptTownList`'s runs a script's filter and stays in
//! C++. The native constructor passes the list it is building, which no other reference reaches
//! during the call.

use crate::cargotype::TownAcceptanceEffect;
use crate::script_list::List;

/// `ScriptTownEffectList::ScriptTownEffectList`: every town effect.
pub(crate) fn script_town_effect_list(list: &mut List) {
    let end = TownAcceptanceEffect::TAE_END.to_underlying();
    for i in TownAcceptanceEffect::TAE_BEGIN.to_underlying()..end {
        list.add_item(i64::from(i), 0);
    }
}

/// `ScriptTownEffectList::ScriptTownEffectList`'s shim for the native constructor.
///
/// # Safety
/// `owner` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_town_effect_list(owner: *mut List) {
    // SAFETY: This function's contract.
    script_town_effect_list(unsafe { &mut *owner });
}
