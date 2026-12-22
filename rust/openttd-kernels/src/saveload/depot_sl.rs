/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `depot_sl.cpp` and `compat/depot_sl_compat.h`: code handling saving and loading of depots.
//! The rows are the depot pool's records (`depot_base.rs`), which the table addresses in place
//! but for their names; a record is reached only between codec calls. The index converts to
//! the ID's width before the pool tests it.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_var, sle_condref, sle_condvar, sleg_condsstr, sleg_condvar,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::staged_texts::StagedTexts;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SLRefType, SaveLoadVersion, Status, VarTypes, corrupt,
    iterate_array, set_array_index, shared_services, version_before,
};
use crate::depot_base::{DEPOT_POOL, Depot, DepotRef, iterate_depots};
use crate::depot_type::DepotID;
use std::cell::Cell;
use std::mem::offset_of;
use std::ptr;

/// `_depot_desc`, with the name at the row's staging and `_town_index` at `town_index`.
fn depot_desc([name]: [*mut Vec<u8>; 1], town_index: *mut u16) -> [SaveLoad; 7] {
    [
        sle_condvar(
            b"xy",
            offset_of!(Depot, xy),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_U32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_6,
        ),
        sle_condvar(
            b"xy",
            offset_of!(Depot, xy),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_6,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condvar(
            b"town_index",
            town_index.cast(),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_141,
        ),
        sle_condref(
            b"town",
            offset_of!(Depot, town),
            SLRefType::REF_TOWN,
            SaveLoadVersion::SLV_141,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"town_cn",
            offset_of!(Depot, town_cn),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_141,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condsstr(
            b"name",
            name,
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_141,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"build_date",
            offset_of!(Depot, build_date),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_142,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// The name of a `Depot`.
#[expect(unsafe_code, reason = "the address of a live record's member")]
fn depot_name() -> StagedTexts<Depot, 1> {
    // SAFETY: `StagedTexts` passes a live item.
    StagedTexts::new([|item| unsafe { &raw mut (*item).name }])
}

/// Original field order for `_depot_desc`.
static DEPOT_SL_COMPAT: [SaveLoadCompat; 6] = [
    slc_var(b"xy"),
    slc_var(b"town_index"),
    slc_var(b"town"),
    slc_var(b"town_cn"),
    slc_var(b"name"),
    slc_var(b"build_date"),
];

/// `DEPTChunkHandler`.
pub(super) struct DeptChunkHandler;

/// The chunk of the depots.
pub(super) static DEPT: DeptChunkHandler = DeptChunkHandler;

impl RustChunkHandler for DeptChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"DEPT")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, town_index) = (depot_name(), Cell::new(0));
        let description = depot_desc(name.addresses(), town_index.as_ptr());
        sl_table_header(services, &description)?;

        for depot in iterate_depots() {
            set_array_index(u32::from(depot.index().base()));
            name.save(services, depot.0, &description)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "DepotID(index) converts the int to uint16_t"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, town_index) = (depot_name(), Cell::new(0));
        let description = depot_desc(name.addresses(), town_index.as_ptr());
        let slt = sl_compat_table_header(services, &description, &DEPOT_SL_COMPAT)?;

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let depot = DEPOT_POOL
                .allocate_at(DepotID::from_base(index as u16), Depot::new)
                .map_err(corrupt)?;
            name.load(services, depot, &slt)?;

            /* Set the town 'pointer' so we can restore it later. */
            if version_before(SaveLoadVersion::SLV_141) {
                DepotRef(depot)
                    .set_town(ptr::without_provenance_mut(usize::from(town_index.get())));
            }
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the reference number `load` stored is a uint16_t"
    )]
    fn fix_pointers(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let (name, town_index) = (depot_name(), Cell::new(0));
        let description = depot_desc(name.addresses(), town_index.as_ptr());
        for depot in iterate_depots() {
            sl_object(services, depot.0.cast(), &description)?;
            if version_before(SaveLoadVersion::SLV_141) {
                let town = depot.town().addr() as u32;
                depot.set_town((shared_services(services).town_by_id)(town));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
