/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `signs_sl.cpp` and `compat/signs_sl_compat.h`: code handling saving and loading of signs.
//! The rows are the sign pool's records (`signs_base.rs`), which the table addresses in place
//! but for their names; a record is reached only between codec calls. The index converts to
//! the ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sleg_condsstr, sleg_condvar,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::staged_texts::StagedTexts;
use super::strings_sl::copy_from_old_name;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, shared_services, version_before, version_before_minor,
};
use crate::company_type::Owner;
use crate::fileio_type::AbstractFileType;
use crate::signs_base::{SIGN_POOL, Sign, SignRef, iterate_signs};
use crate::signs_type::SignID;
use crate::strings_type::StringID;
use std::cell::Cell;
use std::mem::offset_of;

/// Description of a sign within the savegame, with the name at the row's staging: its string
/// ID at `name_id` before `SLV_84`, whose old custom name `SLE_NAME` stores.
fn sign_desc([name]: [*mut Vec<u8>; 1], name_id: *mut u32) -> [SaveLoad; 9] {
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
        sle_condvar(
            b"x",
            offset_of!(Sign, x),
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_5,
        ),
        sle_condvar(
            b"y",
            offset_of!(Sign, y),
            VarTypes::SLE_FILE_I16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_5,
        ),
        sle_condvar(
            b"x",
            offset_of!(Sign, x),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_5,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"y",
            offset_of!(Sign, y),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_5,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"owner",
            offset_of!(Sign, owner),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"z",
            offset_of!(Sign, z),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_164,
        ),
        sle_condvar(
            b"z",
            offset_of!(Sign, z),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_164,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// The name of a `Sign`.
#[expect(unsafe_code, reason = "the address of a live record's member")]
fn sign_name() -> StagedTexts<Sign, 1> {
    // SAFETY: `StagedTexts` passes a live item.
    StagedTexts::new([|item| unsafe { &raw mut (*item).name }])
}

/// Original field order for `_sign_desc`.
static SIGN_SL_COMPAT: [SaveLoadCompat; 5] = [
    slc_var(b"name"),
    slc_var(b"x"),
    slc_var(b"y"),
    slc_var(b"owner"),
    slc_var(b"z"),
];

/// `SIGNChunkHandler`.
pub(super) struct SignChunkHandler;

/// The chunk of the signs.
pub(super) static SIGN: SignChunkHandler = SignChunkHandler;

impl RustChunkHandler for SignChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"SIGN")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, name_id) = (sign_name(), Cell::new(0));
        let description = sign_desc(name.addresses(), name_id.as_ptr());
        sl_table_header(services, &description)?;

        for si in iterate_signs() {
            set_array_index(u32::from(si.index().base()));
            name.save(services, si.0, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "SignID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, name_id) = (sign_name(), Cell::new(0));
        let description = sign_desc(name.addresses(), name_id.as_ptr());
        let slt = sl_compat_table_header(services, &description, &SIGN_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let si = SignRef(
                SIGN_POOL
                    .allocate_at(SignID::from_base(index as u16), Sign::new)
                    .map_err(corrupt)?,
            );
            name_id.set(0);
            let row = name.load(services, si.0, &slt);
            if version_before(SaveLoadVersion::SLV_84) {
                si.take_name(copy_from_old_name(StringID::from_base(name_id.get())));
            }
            row?;
            /* Before version 6.1, signs didn't have owner.
             * Before version 83, invalid signs were determined by si->str == 0.
             * Before version 103, owner could be a bankrupted company.
             *  - we can't use IsValidCompany() now, so this is fixed in AfterLoadGame()
             * All signs that were saved are valid (including those with just 'Sign' and INVALID_OWNER).
             *  - so set owner to OWNER_NONE if needed (signs from pre-version 6.1 would be lost) */
            if version_before_minor(SaveLoadVersion::SLV_6, 1)
                || (version_before(SaveLoadVersion::SLV_83) && si.owner() == Owner::INVALID_OWNER)
            {
                si.set_owner(Owner::OWNER_NONE);
            }

            /* Signs placed in scenario editor shall now be OWNER_DEITY */
            if version_before(SaveLoadVersion::SLV_171)
                && si.owner() == Owner::OWNER_NONE
                && file_type(services) == AbstractFileType::FT_SCENARIO
            {
                si.set_owner(Owner::OWNER_DEITY);
            }
        }
        Ok(())
    }
}

/// `_file_to_saveload.ftype.abstract`.
fn file_type(services: &OpenTTDSaveLoadServices) -> AbstractFileType {
    ((shared_services(services).command_post)().session)().file_to_saveload_abstract()
}

#[cfg(test)]
mod tests;
