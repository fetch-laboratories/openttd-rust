/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `storage_sl.cpp`: code handling saving and loading of persistent storages. The rows are
//! the records of the persistent storage pool (`newgrf_storage.rs`), which the table
//! addresses in place; a record is created through the storage table's indexed allocation
//! and read or written only between codec calls.

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condarr, sle_condvar};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, shared_services,
};
use crate::newgrf_storage::{
    PersistentStorageID, PersistentStorageRecord, PersistentStorageRef, Services,
};
use crate::pool::PoolId;
use crate::services_assert::native_assert;
use std::mem::offset_of;

/// Description of the data to save and load in `PersistentStorage`.
static STORAGE_DESC: [SaveLoad; 3] = [
    sle_condvar(
        b"grfid",
        offset_of!(PersistentStorageRecord, base.grfid),
        VarTypes::SLE_UINT32,
        SaveLoadVersion::SLV_6,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condarr(
        b"storage",
        offset_of!(PersistentStorageRecord, storage),
        VarTypes::SLE_UINT32,
        16,
        SaveLoadVersion::SLV_161,
        SaveLoadVersion::SLV_EXTEND_PERSISTENT_STORAGE,
    ),
    sle_condarr(
        b"storage",
        offset_of!(PersistentStorageRecord, storage),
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

/// The storage table, which the sprite group table binds for the process.
fn storage(services: &OpenTTDSaveLoadServices) -> &Services {
    shared_services(services).sprite_groups().storage()
}

impl RustChunkHandler for PsacChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"PSAC")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(services, &STORAGE_DESC, &STORAGE_SL_COMPAT)?;
        let storage = storage(services);

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            native_assert!(PersistentStorageRef::can_allocate_item(storage));
            // `new (PersistentStorageID(index)) PersistentStorage(0, GSF_INVALID, TileIndex{})`:
            // the index converts to the ID's `uint32_t`, and the pool's indexed allocation
            // rejects an index out of range, then one in use, before constructing.
            #[expect(
                clippy::cast_sign_loss,
                reason = "PersistentStorageID(index) converts the int to uint32_t"
            )]
            let id = PersistentStorageID::from_base(index as u32);
            if id >= PersistentStorageID::End {
                return Err(corrupt(format!(
                    "PersistentStorage index {} out of range ({})",
                    id.index(),
                    PersistentStorageID::End.index()
                )));
            }
            // SAFETY: the pool's descriptor lives for the process; nothing changes the pool
            // during the load.
            #[expect(unsafe_code, reason = "a slot load of the live storage pool")]
            let in_use = !unsafe { storage.pool().shell(id) }.is_null();
            if in_use {
                return Err(corrupt(format!(
                    "PersistentStorage index {} already in use",
                    id.index()
                )));
            }
            let ps = (storage.new_storage_at)(id.base());
            sl_object(services, ps.cast(), &slt)?;
        }
        Ok(())
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &STORAGE_DESC)?;
        let storage = storage(services);

        /* Write the industries */
        // SAFETY: the pool's descriptor lives for the process; nothing changes the pool
        // during the save.
        #[expect(unsafe_code, reason = "iteration of the live storage pool")]
        for (index, _, record) in unsafe { storage.pool().iter() } {
            // SAFETY: a live slot's record is a live storage.
            #[expect(unsafe_code, reason = "the record of a live slot")]
            let ps = unsafe { PersistentStorageRef::of_live(record) };
            ps.clear_changes();
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a pool index is below PersistentStorageID::End"
            )]
            set_array_index(index as u32);
            sl_object(services, ps.record().cast(), &STORAGE_DESC)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
