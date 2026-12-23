/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `subsidy_sl.cpp` and `compat/subsidy_sl_compat.h`: code handling saving and loading of
//! subsidies. The rows are the subsidy pool's records (`subsidy_base.rs`), which the table
//! addresses in place; a record is reached only between codec calls. The index converts to the
//! ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index,
};
use crate::subsidy_base::{SUBSIDY_POOL, Subsidy};
use crate::subsidy_type::SubsidyID;
use std::mem::offset_of;

/// `_subsidies_desc`.
static SUBSIDIES_DESC: [SaveLoad; 10] = [
    sle_var(
        b"cargo_type",
        offset_of!(Subsidy, cargo_type),
        VarTypes::SLE_UINT8,
    ),
    sle_condvar(
        b"remaining",
        offset_of!(Subsidy, remaining),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_CUSTOM_SUBSIDY_DURATION,
    ),
    sle_condvar(
        b"remaining",
        offset_of!(Subsidy, remaining),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_CUSTOM_SUBSIDY_DURATION,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"awarded",
        offset_of!(Subsidy, awarded),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_125,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"src_type",
        offset_of!(Subsidy, src.r#type),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_125,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"dst_type",
        offset_of!(Subsidy, dst.r#type),
        VarTypes::SLE_UINT8,
        SaveLoadVersion::SLV_125,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"src",
        offset_of!(Subsidy, src.id),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_5,
    ),
    sle_condvar(
        b"src",
        offset_of!(Subsidy, src.id),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_5,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"dst",
        offset_of!(Subsidy, dst.id),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_5,
    ),
    sle_condvar(
        b"dst",
        offset_of!(Subsidy, dst.id),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_5,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_subsidies_desc`.
static SUBSIDIES_SL_COMPAT: [SaveLoadCompat; 7] = [
    slc_var(b"cargo_type"),
    slc_var(b"remaining"),
    slc_var(b"awarded"),
    slc_var(b"src_type"),
    slc_var(b"dst_type"),
    slc_var(b"src"),
    slc_var(b"dst"),
];

/// `SUBSChunkHandler`.
pub(super) struct SubsChunkHandler;

/// The chunk of the subsidies.
pub(super) static SUBS: SubsChunkHandler = SubsChunkHandler;

impl RustChunkHandler for SubsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"SUBS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    #[expect(unsafe_code, reason = "reads the live subsidy's index")]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &SUBSIDIES_DESC)?;

        for s in SUBSIDY_POOL.iter() {
            // SAFETY: A live subsidy; one field-sized read.
            set_array_index(u32::from(unsafe { (*s).index }.base()));
            sl_object(services, s.cast(), &SUBSIDIES_DESC)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "SubsidyID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &SUBSIDIES_DESC, &SUBSIDIES_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let s = SUBSIDY_POOL
                .allocate_at(SubsidyID::from_base(index as u16), Subsidy::new)
                .map_err(corrupt)?;
            sl_object(services, s.cast(), &slt)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
