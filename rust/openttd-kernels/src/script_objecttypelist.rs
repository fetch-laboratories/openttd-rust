/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all available object types (`script_objecttypelist.cpp`): the `ScriptObjectTypeList`
//! constructor. The native constructor passes the list it is building, which no other reference
//! reaches during the call.

use crate::newgrf_object::ObjectSpec;
use crate::object_type::ObjectType;
use crate::script_list::List;
use crate::script_objecttype::is_valid_object_type;

/// `ScriptObjectTypeList::ScriptObjectTypeList`: the object types that are ever available. The
/// index of a specification is its place in the specifications, which hold at most
/// `NUM_OBJECTS`.
pub(crate) fn script_object_type_list(list: &mut List) {
    for object_type in (0..ObjectType::NUM_OBJECTS.base()).take(ObjectSpec::count()) {
        if is_valid_object_type(ObjectType::from_base(object_type)) {
            list.add_item(i64::from(object_type), 0);
        }
    }
}

/// [`script_object_type_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_object_type_list(list: *mut List) {
    // SAFETY: The caller's contract.
    script_object_type_list(unsafe { &mut *list });
}
