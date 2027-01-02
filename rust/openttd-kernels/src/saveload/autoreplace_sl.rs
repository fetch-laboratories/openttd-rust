/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `autoreplace_sl.cpp`: code handling saving and loading of autoreplace rules. The `ERNW`
//! handler reads and writes `autoreplace_base::ENGINE_RENEW_POOL` directly; a renewal's record
//! is written only between codec calls or through the address its table hands the codec.
#![deny(unsafe_code)]

use super::chunks::{RustChunkHandler, chunk};
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sle_ref, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt, next_row,
    set_array_index, version_before,
};
use crate::autoreplace_base::{ENGINE_RENEW_POOL, EngineRenewID, iterate};
use crate::fleet::{EngineRenewRef, Renew};
use crate::group_type::GroupID;
use std::mem::offset_of;

/// `_engine_renew_desc`.
static ENGINE_RENEW_DESC: [SaveLoad; 5] = [
    sle_var(b"from", offset_of!(Renew, from), VarTypes::SLE_UINT16),
    sle_var(b"to", offset_of!(Renew, to), VarTypes::SLE_UINT16),
    sle_ref(
        b"next",
        offset_of!(Renew, next),
        SLRefType::REF_ENGINE_RENEWS,
    ),
    sle_condvar(
        b"group_id",
        offset_of!(Renew, group_id),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_60,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"replace_when_old",
        offset_of!(Renew, replace_when_old),
        VarTypes::SLE_BOOL,
        SaveLoadVersion::SLV_175,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_engine_renew_desc`.
static ENGINE_RENEW_SL_COMPAT: [SaveLoadCompat; 5] = [
    slc_var(b"from"),
    slc_var(b"to"),
    slc_var(b"next"),
    slc_var(b"group_id"),
    slc_var(b"replace_when_old"),
];

/// The `ERNW` chunk.
pub(super) struct ErnwChunkHandler;
pub(super) static ERNW: ErnwChunkHandler = ErnwChunkHandler;

/// `new (EngineRenewID(index)) EngineRenew()` in [`ENGINE_RENEW_POOL`].
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`EngineRenewID(index)` of the `int` array index"
)]
fn new_at(index: i32) -> Result<EngineRenewRef, super::OpenTTDRustSaveLoadStatus> {
    let index = EngineRenewID::from_base(index as u16);
    let record = ENGINE_RENEW_POOL
        .allocate_at(index, Renew::new)
        .map_err(corrupt)?;
    Ok(EngineRenewRef::of(record).expect("a new renewal has a record"))
}

impl RustChunkHandler for ErnwChunkHandler {
    chunk!(b"ERNW", CH_TABLE);

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ENGINE_RENEW_DESC)?;

        for er in iterate() {
            set_array_index(u32::from(er.index().base()));
            sl_object(services, er.as_ptr().cast(), &ENGINE_RENEW_DESC)?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &ENGINE_RENEW_DESC, &ENGINE_RENEW_SL_COMPAT)?;

        while let Some(index) = next_row()? {
            let er = new_at(index)?;
            sl_object(services, er.as_ptr().cast(), &slt)?;

            /* Advanced vehicle lists, ungrouped vehicles got added */
            if version_before(SaveLoadVersion::SLV_60)
                || (version_before(SaveLoadVersion::SLV_71)
                    && er.group_id() == GroupID::DEFAULT_GROUP)
            {
                er.set_group_id(GroupID::ALL_GROUP);
            }
        }
        Ok(())
    }

    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        for er in iterate() {
            sl_object(services, er.as_ptr().cast(), &ENGINE_RENEW_DESC)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
