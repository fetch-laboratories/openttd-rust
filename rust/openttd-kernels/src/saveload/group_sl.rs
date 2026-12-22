/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `group_sl.cpp` and `compat/group_sl_compat.h`: code handling saving and loading of groups.
//! The rows are the group pool's records (`group.rs`), which the table addresses in place but
//! for their names; a record is reached only between codec calls. The index converts to the
//! ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_condvar, sle_var, sleg_condsstr, sleg_condvar,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::staged_texts::StagedTexts;
use super::strings_sl::copy_from_old_name;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, version_before,
};
use crate::group::{GROUP_POOL, Group, GroupRef};
use crate::group_type::GroupID;
use crate::strings_type::StringID;
use std::cell::Cell;
use std::mem::offset_of;

/// `_group_desc`, with the name at the row's staging: its string ID at `name_id` before
/// `SLV_84`, whose old custom name `SLE_NAME` stores.
fn group_desc([name]: [*mut Vec<u8>; 1], name_id: *mut u32) -> [SaveLoad; 10] {
    [
        sleg_condvar(
            b"name",
            name_id.cast(),
            VarTypes::SLE_STRINGID,
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_84,
        ),
        sleg_condsstr(
            b"name",
            name,
            VarTypes::SLE_STR.or(VarTypes::SLF_ALLOW_CONTROL),
            SaveLoadVersion::SLV_84,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(b"owner", offset_of!(Group, owner), VarTypes::SLE_UINT8),
        sle_var(
            b"vehicle_type",
            offset_of!(Group, vehicle_type),
            VarTypes::SLE_UINT8,
        ),
        sle_var(b"flags", offset_of!(Group, flags), VarTypes::SLE_UINT8),
        sle_condvar(
            b"livery.in_use",
            offset_of!(Group, livery.in_use),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_GROUP_LIVERIES,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"livery.colour1",
            offset_of!(Group, livery.colour1),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_GROUP_LIVERIES,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"livery.colour2",
            offset_of!(Group, livery.colour2),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_GROUP_LIVERIES,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"parent",
            offset_of!(Group, parent),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_189,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"number",
            offset_of!(Group, number),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_GROUP_NUMBERS,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// The name of a `Group`.
#[expect(unsafe_code, reason = "the address of a live record's member")]
fn group_name() -> StagedTexts<Group, 1> {
    // SAFETY: The member is addressed in a live pool item, with no reference formed.
    StagedTexts::new([|g| unsafe { &raw mut (*g).name }])
}

/// Original field order for `_group_desc`.
static GROUP_SL_COMPAT: [SaveLoadCompat; 9] = [
    slc_var(b"name"),
    slc_null(
        2,
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_164,
    ),
    slc_var(b"owner"),
    slc_var(b"vehicle_type"),
    slc_var(b"flags"),
    slc_var(b"livery.in_use"),
    slc_var(b"livery.colour1"),
    slc_var(b"livery.colour2"),
    slc_var(b"parent"),
];

/// `GRPSChunkHandler`.
pub(super) struct GrpsChunkHandler;

/// The chunk of the groups.
pub(super) static GRPS: GrpsChunkHandler = GrpsChunkHandler;

impl RustChunkHandler for GrpsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"GRPS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, name_id) = (group_name(), Cell::new(0));
        let description = group_desc(name.addresses(), name_id.as_ptr());
        sl_table_header(services, &description)?;

        for g in GroupRef::iterate() {
            set_array_index(u32::from(g.index().base()));
            name.save(services, g.0, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "GroupID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, name_id) = (group_name(), Cell::new(0));
        let description = group_desc(name.addresses(), name_id.as_ptr());
        let slt = sl_compat_table_header(services, &description, &GROUP_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let g = GroupRef(
                GROUP_POOL
                    .allocate_at(GroupID::from_base(index as u16), Group::new)
                    .map_err(corrupt)?,
            );
            name_id.set(0);
            let row = name.load(services, g.0, &slt);
            if version_before(SaveLoadVersion::SLV_84) {
                g.set_name(&copy_from_old_name(StringID::from_base(name_id.get())));
            }
            row?;

            if version_before(SaveLoadVersion::SLV_189) {
                g.set_parent(GroupID::Invalid);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
