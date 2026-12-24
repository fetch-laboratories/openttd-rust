/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `NewGRF` info for scripts (`script/api/script_newgrf.cpp`): the list of the loaded files that
//! are not static, and the queries of one of them.
//!
//! A script's ID of a file is its GRF ID with the bytes swapped. The current list and its
//! configs are live, and the caller holds the game-state mutex, under which alone they change.

use crate::newgrf_config::{GRFConfig, GRFConfigFlag, grfconfig, list_at, list_len};
use crate::script_list::List;

/// The configs of `_grfconfig` that are not static, in the list's order.
#[expect(unsafe_code, reason = "borrows the live configs of the current list")]
fn configs() -> impl Iterator<Item = &'static GRFConfig> {
    let list = grfconfig();
    (0..list_len(list))
        // SAFETY: The module's contract: a live config, which nothing changes during the walk.
        .map(move |index| unsafe { &*list_at(list, index) })
        .filter(|c| !c.flags.test(GRFConfigFlag::Static))
}

/// The first config with the script's ID `grfid`, `std::byteswap(GB(grfid, 0, 32))`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "GB(grfid, 0, 32) of an SQInteger"
)]
fn find(grfid: i64) -> Option<&'static GRFConfig> {
    let grfid = (grfid as u32).swap_bytes(); // Match people's expectations.

    configs().find(|c| c.ident.grfid == grfid)
}

/// `ScriptNewGRFList::ScriptNewGRFList`: create a list of loaded `NewGRFs`.
pub(crate) fn script_newgrf_list(list: &mut List) {
    for c in configs() {
        list.add_item(i64::from(c.ident.grfid.swap_bytes()), 0);
    }
}

/// `ScriptNewGRF::IsLoaded`: check if a `NewGRF` with a given grfid is loaded.
pub(crate) fn is_loaded(grfid: i64) -> bool {
    find(grfid).is_some()
}

/// `ScriptNewGRF::GetVersion`: get the version of a loaded `NewGRF`, or 0 for one that is not
/// loaded.
pub(crate) fn get_version(grfid: i64) -> i64 {
    find(grfid).map_or(0, |c| i64::from(c.version))
}

/// [`script_newgrf_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_newgrf_list(list: *mut List) {
    // SAFETY: The caller's contract.
    script_newgrf_list(unsafe { &mut *list });
}

/// `ScriptNewGRF::IsLoaded`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_newgrf_is_loaded(grfid: i64) -> u8 {
    u8::from(is_loaded(grfid))
}

/// `ScriptNewGRF::GetVersion`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_newgrf_get_version(grfid: i64) -> i64 {
    get_version(grfid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industrytype::NativeVec;
    use crate::newgrf_config::{append_to_grf_config_list, clear_grf_config_list, new_config};

    /// A static file, which no scenario loads, is hidden from every query.
    #[test]
    fn static_files_are_hidden_from_scripts() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        clear_grf_config_list(grfconfig());
        for (grfid, is_static) in [(0x0403_0202, true), (0x0403_0201, false)] {
            let mut c = GRFConfig::new(NativeVec::new());
            c.ident.grfid = grfid;
            c.version = 6;
            c.flags.set_to(GRFConfigFlag::Static, is_static);
            append_to_grf_config_list(grfconfig(), new_config(c));
        }

        let answers = [0x0102_0304, 0x0202_0304].map(|id| (is_loaded(id), get_version(id)));
        clear_grf_config_list(grfconfig());
        assert_eq!(answers, [(true, 6), (false, 0)]);
    }
}
