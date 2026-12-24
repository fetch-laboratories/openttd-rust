/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build objects (`script_objecttype.cpp`): the object type queries and
//! the preconditions of `BuildObject`. A specification a lookup returns is live until the
//! `NewGRFs` are loaded again, which no script call reaches.

use crate::math::is_inside_bs;
use crate::newgrf_object::ObjectSpec;
use crate::object_type::ObjectType;
use crate::objects::{self, CmdBuildObject, is_ever_available, object_mngr_get_id};
use crate::raw_field::read_field;
use crate::script_error::{enforce_deity_or_company_mode_valid, enforce_precondition};
use crate::script_host::{self, Services};
use crate::script_object::CommandPlan;
use crate::tile_type::TileIndex;

/// `ScriptObjectType::IsValidObjectType`: the specification when it is valid, for the queries
/// that read it.
fn get_valid_object_type(object_type: ObjectType) -> Option<*const ObjectSpec> {
    if usize::from(object_type.base()) >= ObjectSpec::count() {
        return None;
    }
    let spec = ObjectSpec::get(object_type);
    is_ever_available(objects::services(), spec).then_some(spec)
}

/// `ScriptObjectType::IsValidObjectType`: checks whether the given object-type is valid.
pub(crate) fn is_valid_object_type(object_type: ObjectType) -> bool {
    get_valid_object_type(object_type).is_some()
}

/// `ScriptObjectType::GetViews`: get the number of views for an object-type.
#[expect(unsafe_code, reason = "a field-sized load of the live specification")]
pub(crate) fn get_views(object_type: ObjectType) -> i64 {
    let spec = get_valid_object_type(object_type);
    enforce_precondition(spec.is_some());
    spec.map_or(0, |spec| i64::from(read_field!(spec, views)))
}

/// `ScriptObjectType::BuildObject`: build an object of the specified type.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the command's uint8_t of a view below the specification's uint8_t count"
)]
pub(crate) fn build_object(
    s: &Services,
    object_type: ObjectType,
    view: i64,
    tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(s.command.shared) {
        return false;
    }
    if !enforce_precondition(is_valid_object_type(object_type)) {
        return false;
    }
    if !enforce_precondition(view >= 0 && view < get_views(object_type)) {
        return false;
    }
    if !enforce_precondition(script_host::world(s).is_valid_tile(tile)) {
        return false;
    }

    plan.write(&CmdBuildObject {
        tile,
        r#type: object_type,
        view: view as u8,
    });
    true
}

/// `ScriptObjectType::ResolveNewGRFID`: get a specific object-type ID, by its `NewGRF` and its ID
/// within it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "IsInsideBS's size_t, GB(grfid, 0, 32) and the manager's uint16_t"
)]
pub(crate) fn resolve_newgrf_id(grfid: i64, grf_local_id: i64) -> ObjectType {
    if !enforce_precondition(is_inside_bs(
        grf_local_id as usize,
        0x00,
        usize::from(ObjectType::NUM_OBJECTS_PER_GRF.base()),
    )) {
        return ObjectType::INVALID_OBJECT_TYPE;
    }

    let grfid = (grfid as u32).swap_bytes(); // Match people's expectations.
    ObjectType::from_base(object_mngr_get_id(grf_local_id as u16, grfid))
}

/// `ScriptObjectType::IsValidObjectType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_object_type_is_valid(object_type: ObjectType) -> u8 {
    u8::from(is_valid_object_type(object_type))
}

/// `ScriptObjectType::GetViews`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_object_type_views(object_type: ObjectType) -> i64 {
    get_views(object_type)
}

/// `ScriptObjectType::BuildObject`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_object_type_build(
    plan: &mut CommandPlan,
    s: &Services,
    object_type: ObjectType,
    view: i64,
    tile: u32,
) -> u8 {
    u8::from(build_object(
        s,
        object_type,
        view,
        TileIndex::from_base(tile),
        plan,
    ))
}

/// `ScriptObjectType::ResolveNewGRFID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_object_type_resolve_newgrf_id(
    grfid: i64,
    grf_local_id: i64,
) -> ObjectType {
    resolve_newgrf_id(grfid, grf_local_id)
}
