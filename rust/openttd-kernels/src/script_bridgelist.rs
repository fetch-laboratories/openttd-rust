/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all available bridges (`script_bridgelist.cpp`): the `ScriptBridgeList` and
//! `ScriptBridgeList_Length` constructors. The module contract is `script_tile.rs`'s; the
//! native constructor passes the list it is building, which no other reference reaches during
//! the call.

use crate::script_bridge;
use crate::script_host::Services;
use crate::script_list::List;
use crate::tunnelbridge_cmd::TunnelBridgeServices;

/// `ScriptBridgeList::ScriptBridgeList`: create a list of bridges.
pub(crate) fn script_bridge_list(tb: &TunnelBridgeServices, list: &mut List) {
    for j in 0..crate::bridge::MAX_BRIDGES {
        if script_bridge::is_valid_bridge(tb, j) {
            list.add_item(i64::from(j), 0);
        }
    }
}

/// `ScriptBridgeList_Length::ScriptBridgeList_Length`: create a list of bridges that can be
/// built on a specific length.
pub(crate) fn script_bridge_list_length(
    shared: &crate::services::Services,
    tb: &TunnelBridgeServices,
    list: &mut List,
    length: i64,
) {
    for j in 0..crate::bridge::MAX_BRIDGES {
        if script_bridge::is_valid_bridge(tb, j)
            && length >= script_bridge::get_min_length(tb, j)
            && length <= script_bridge::get_max_length(shared, tb, j)
        {
            list.add_item(i64::from(j), 0);
        }
    }
}

/// `ScriptBridgeList::ScriptBridgeList`'s shim for the native constructor.
/// # Safety
/// `owner` is the live list of the constructing object.
#[allow(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_bridge_list(
    tb: &TunnelBridgeServices,
    owner: *mut List,
) {
    // SAFETY: caller contract.
    script_bridge_list(tb, unsafe { &mut *owner });
}

/// `ScriptBridgeList_Length::ScriptBridgeList_Length`'s shim for the native constructor.
/// # Safety
/// `owner` is the live list of the constructing object.
#[allow(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_bridge_list_length(
    s: &Services,
    tb: &TunnelBridgeServices,
    owner: *mut List,
    length: i64,
) {
    // SAFETY: caller contract.
    script_bridge_list_length(s.command.shared, tb, unsafe { &mut *owner }, length);
}
