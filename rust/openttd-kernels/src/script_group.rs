/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to put vehicles into groups (`script_group.cpp`): the group validity predicate
//! the script API bodies call.

use crate::group::GroupRef;
use crate::group_type::GroupID;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host;
use crate::services::Services;

/// `ScriptGroup::IsValidGroup`: checks whether the given group is valid. No group belongs to a
/// deity, which gets false without an error.
pub(crate) fn is_valid_group(shared: &Services, group_id: GroupID) -> bool {
    if !enforce_deity_or_company_mode_valid(shared) {
        return false;
    }
    GroupRef::get_if_valid(group_id).is_some_and(|g| g.owner() == script_host::get_company())
}

/// [`is_valid_group`] for the native `ScriptGroup::IsValidGroup` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_group_is_valid_group(
    s: &script_host::Services,
    group_id: u16,
) -> u8 {
    u8::from(is_valid_group(
        s.command.shared,
        GroupID::from_base(group_id),
    ))
}
