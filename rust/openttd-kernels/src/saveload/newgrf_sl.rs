/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_sl.cpp`'s `NewGRFMappingChunkHandler`: the mapping between a spec and the `NewGRF`
//! it came from, saved for each override manager. The rows are the manager's Rust-defined
//! `EntityIDMapping` records (`override_manager.rs`), which the table addresses in place;
//! nothing resizes them while a chunk runs.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{SaveLoad, SaveLoadCompat, slc_var, sle_condvar, sle_var};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index,
};
use crate::override_manager::{EntityIDMapping, OverrideManagerBase};
use std::mem::offset_of;

/// Save and load the mapping between a spec and the `NewGRF` it came from.
static NEWGRF_MAPPING_DESC: [SaveLoad; 5] = [
    sle_var(
        b"grfid",
        offset_of!(EntityIDMapping, grfid),
        VarTypes::SLE_UINT32,
    ),
    sle_condvar(
        b"entity_id",
        offset_of!(EntityIDMapping, entity_id),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_EXTEND_ENTITY_MAPPING,
    ),
    sle_condvar(
        b"entity_id",
        offset_of!(EntityIDMapping, entity_id),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_EXTEND_ENTITY_MAPPING,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
    sle_condvar(
        b"substitute_id",
        offset_of!(EntityIDMapping, substitute_id),
        VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
        SaveLoadVersion::SL_MIN_VERSION,
        SaveLoadVersion::SLV_EXTEND_ENTITY_MAPPING,
    ),
    sle_condvar(
        b"substitute_id",
        offset_of!(EntityIDMapping, substitute_id),
        VarTypes::SLE_UINT16,
        SaveLoadVersion::SLV_EXTEND_ENTITY_MAPPING,
        SaveLoadVersion::SL_MAX_VERSION,
    ),
];

/// Original field order for `_newgrf_mapping_desc`.
static NEWGRF_MAPPING_SL_COMPAT: [SaveLoadCompat; 3] = [
    slc_var(b"grfid"),
    slc_var(b"entity_id"),
    slc_var(b"substitute_id"),
];

/// `NewGRFMappingChunkHandler`: the chunk `id` of the override manager `mapping` returns.
pub(super) struct NewGRFMappingChunkHandler {
    pub(super) id: &'static [u8; 4],
    pub(super) mapping: fn() -> *mut OverrideManagerBase,
}

/// The manager's operations, each a borrow of the manager its native owner holds for the
/// process that ends before it returns.
#[allow(
    unsafe_code,
    reason = "the override manager its native owner holds for the process"
)]
impl NewGRFMappingChunkHandler {
    /// `mapping.GetMaxMapping()`.
    fn max_mapping(mapping: *mut OverrideManagerBase) -> u16 {
        // SAFETY: The manager is live; the borrow ends with the call.
        unsafe { (*mapping).max_entities() }
    }

    /// `&mapping.mappings[id]`, for an `id` below the manager's entity count, whose fields
    /// the codec reads and writes in place.
    fn row(mapping: *mut OverrideManagerBase, id: u16) -> *mut EntityIDMapping {
        // SAFETY: The manager is live; the borrow ends with the call.
        unsafe { (*mapping).mappings(id) }
    }

    /// `row.grfid == 0 && row.entity_id == 0`.
    fn is_unset(row: *const EntityIDMapping) -> bool {
        // SAFETY: A row of the live manager, each field read in place.
        unsafe { (*row).grfid == 0 && (*row).entity_id == 0 }
    }

    /// `mapping.ResetMapping()`.
    fn reset_mapping(mapping: *mut OverrideManagerBase) {
        // SAFETY: The manager is live; the borrow ends with the call.
        unsafe { (*mapping).reset_mapping() };
    }
}

impl RustChunkHandler for NewGRFMappingChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*self.id)
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    /// Save a GRF ID + local id -> `OpenTTD`'s id mapping.
    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &NEWGRF_MAPPING_DESC)?;

        let mapping = (self.mapping)();
        for i in 0..Self::max_mapping(mapping) {
            let row = Self::row(mapping, i);
            if Self::is_unset(row) {
                continue;
            }
            set_array_index(u32::from(i));
            sl_object(services, row.cast(), &NEWGRF_MAPPING_DESC)?;
        }
        Ok(())
    }

    /// Load a GRF ID + local id -> `OpenTTD`'s id mapping.
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt =
            sl_compat_table_header(services, &NEWGRF_MAPPING_DESC, &NEWGRF_MAPPING_SL_COMPAT)?;

        /* Clear the current mapping stored.
         * This will create the manager if ever it is not yet done */
        let mapping = (self.mapping)();
        Self::reset_mapping(mapping);

        let max_id = u32::from(Self::max_mapping(mapping));

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                return Ok(());
            }
            if index as u32 >= max_id {
                return Err(corrupt("Too many NewGRF entity mappings"));
            }
            sl_object(services, Self::row(mapping, index as u16).cast(), &slt)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_codec::{CH_TABLE, FILE_U16, FILE_U32, TestCodec, array, field, gamma};
    use super::super::{SL_STATUS_CORRUPT, SaveLoadVersion};
    use super::NewGRFMappingChunkHandler;
    use crate::override_manager::{EntityIDMapping, OverrideManagerBase};

    /// A manager of four entities, for the tests alone.
    fn manager() -> *mut OverrideManagerBase {
        static MANAGER: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        std::ptr::with_exposed_provenance_mut(*MANAGER.get_or_init(|| {
            Box::into_raw(Box::new(OverrideManagerBase::new(0, 4, 0))).expose_provenance()
        }))
    }

    static TEST: NewGRFMappingChunkHandler = NewGRFMappingChunkHandler {
        id: b"TEST",
        mapping: manager,
    };

    /// Store `mapping` as entity `id`.
    #[allow(
        unsafe_code,
        reason = "a row of the test manager, under the test codec"
    )]
    fn set(id: u16, mapping: EntityIDMapping) {
        // SAFETY: The test manager, under the test codec.
        unsafe { *(*manager()).mappings(id) = mapping };
    }

    /// Saving skips each entity whose GRF ID and entity ID are both 0, whatever its
    /// substitute, as an empty array element.
    #[test]
    fn mapping_save_skips_empty_entities() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        set(
            0,
            EntityIDMapping {
                grfid: 0,
                entity_id: 0,
                substitute_id: 0,
            },
        );
        set(
            1,
            EntityIDMapping {
                grfid: 0x0102_0304,
                entity_id: 5,
                substitute_id: 6,
            },
        );
        set(
            2,
            EntityIDMapping {
                grfid: 0,
                entity_id: 0,
                substitute_id: 7,
            },
        );
        set(
            3,
            EntityIDMapping {
                grfid: 0,
                entity_id: 9,
                substitute_id: 0,
            },
        );

        let header = [
            field(FILE_U32, b"grfid"),
            field(FILE_U16, b"entity_id"),
            field(FILE_U16, b"substitute_id"),
            vec![0],
        ]
        .concat();
        let mut expected = b"TEST".to_vec();
        expected.push(CH_TABLE);
        for element in [
            header,
            vec![],
            vec![1, 2, 3, 4, 0, 5, 0, 6],
            vec![],
            vec![0, 0, 0, 0, 0, 9, 0, 0],
        ] {
            expected.extend(gamma(element.len() + 1));
            expected.extend(element);
        }
        expected.push(0);

        let (status, bytes) = codec.save(&TEST);
        assert_eq!(status, Ok(()));
        assert_eq!(bytes, expected);
    }

    /// Loading rejects an entity index at or past the manager's entity count.
    #[test]
    fn mapping_load_rejects_too_many_entities() {
        let codec = TestCodec::new(SaveLoadVersion::SAVEGAME_VERSION);
        let header = [field(FILE_U32, b"grfid"), vec![0]].concat();
        let row = [0, 0, 0, 1];
        let loaded = codec.load(
            &TEST,
            &array(CH_TABLE, Some(&header), &[&row, &row, &row, &row, &row]),
        );
        assert_eq!(loaded.status, Err(SL_STATUS_CORRUPT));
        assert_eq!(loaded.error, b"Too many NewGRF entity mappings");
    }
}
