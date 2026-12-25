/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `storage_sl.cpp`: code handling saving and loading of persistent storages. The rows are
//! the records of the persistent storage pool (`newgrf_storage.rs`), which the table
//! addresses in place, read or written only between codec calls.

use super::chunks::{RustChunkHandler, chunk};
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condarr, sle_condvar};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, next_row, set_array_index,
};
use crate::newgrf::GrfSpecFeature;
use crate::newgrf_storage::{
    PersistentStorage, PersistentStorageID, PersistentStorageRef, STORAGE_POOL,
};
use crate::services_assert::native_assert;
use crate::tile_type::TileIndex;
use std::mem::offset_of;

/// Description of the data to save and load in `PersistentStorage`.
static STORAGE_DESC: [SaveLoad; 3] = [
    sle_condvar(
        b"grfid",
        offset_of!(PersistentStorage, grfid),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_6,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condarr(
        b"storage",
        offset_of!(PersistentStorage, storage),
        VarTypes::SLE_UINT32,
        16,
        SaveLoadVersion::SLV_161,
        SaveLoadVersion::SLV_EXTEND_PERSISTENT_STORAGE,
    ),
    sle_condarr(
        b"storage",
        offset_of!(PersistentStorage, storage),
        VarTypes::SLE_UINT32,
        256,
        SaveLoadVersion::SLV_EXTEND_PERSISTENT_STORAGE,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_storage_desc`.
static STORAGE_SL_COMPAT: [SaveLoadCompat; 2] = [slc_var(b"grfid"), slc_var(b"storage")];

/// Persistent storage data.
pub(super) struct PsacChunkHandler;

/// The chunk of the persistent storages.
pub(super) static PSAC: PsacChunkHandler = PsacChunkHandler;

impl RustChunkHandler for PsacChunkHandler {
    chunk!(b"PSAC", CH_TABLE);

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &STORAGE_DESC, &STORAGE_SL_COMPAT)?;

        while let Some(index) = next_row(services)? {
            native_assert!(STORAGE_POOL.can_allocate(1));
            // The row's index converts to the ID's `uint32_t`.
            let ps = STORAGE_POOL
                .allocate_at(PersistentStorageID::from_base(index as u32), |index| {
                    PersistentStorage::new(
                        index,
                        0,
                        GrfSpecFeature::GSF_INVALID,
                        TileIndex::from_base(0),
                    )
                })
                .map_err(corrupt)?;
            sl_object(services, ps.cast(), &slt)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "SlSetArrayIndex(ps->index), whose index is below PersistentStorageID::End"
    )]
    #[expect(
        unsafe_code,
        reason = "iteration of the live storage pool and its records"
    )]
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &STORAGE_DESC)?;

        /* Write the industries */
        for (index, record) in STORAGE_POOL.iter_slots() {
            // SAFETY: a live slot's record is a live storage.
            let ps = unsafe { PersistentStorageRef::of_live(record) };
            ps.clear_changes();
            set_array_index(index as u32);
            sl_object(services, record.cast(), &STORAGE_DESC)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
