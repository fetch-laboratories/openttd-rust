/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_sl.cpp` and `compat/newgrf_sl_compat.h`: code handling saving and loading of
//! `NewGRF` mappings and the `NewGRF` config.
//!
//! `NewGRFMappingChunkHandler` saves the mapping between a spec and the `NewGRF` it came
//! from, for each override manager. The rows are the manager's Rust-defined
//! `EntityIDMapping` records (`override_manager.rs`), which the table addresses in place;
//! nothing resizes them while a chunk runs.
//!
//! `NGRF` saves the configs of `_grfconfig` (`newgrf_config.rs`), whose rows the table
//! addresses in place; the preview loads into `_load_check_data.grfconfig`, which C++ still
//! stores and the codec's address record names. The handler's `param` and `num_params` are
//! process-wide statics, as the original's `static inline` members: a row whose header
//! lacks either keeps the value of the row or load before. Every access is serialized by the
//! game-state mutex; the codec loads and stores each field in place and forms no reference.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_var, sle_arr, sle_condvar, sle_var, sleg_arr, sleg_sstr, sleg_var,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarTypes, corrupt, iterate_array,
    set_array_index, shared_services, version_before,
};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::md5::MD5_HASH_BYTES;
use crate::newgrf_config::{
    GRFConfig, GRFConfigFlag, GRFConfigFlags, GRFConfigList, GRFIdentifier,
    append_static_grf_configs, append_to_grf_config_list, clear_grf_config_list, delete_config,
    grfconfig, list_at, list_len, new_config, reset_grf_config,
};
use crate::openttd::GameMode;
use crate::override_manager::{EntityIDMapping, OverrideManagerBase};
use std::ffi::c_void;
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

/// `NGRFChunkHandler::param`: the parameters of the row being saved or loaded.
static PARAM: GameState<[u32; GRFConfig::MAX_NUM_PARAMS as usize]> =
    GameState::new([0; GRFConfig::MAX_NUM_PARAMS as usize]);

/// `NGRFChunkHandler::num_params`: the number of parameters of the row being saved or loaded.
static NUM_PARAMS: GameState<u8> = GameState::new(0);

/// `NGRFChunkHandler::description`, with `filename` at the handler's local.
fn grfconfig_desc(filename: *mut Vec<u8>) -> [SaveLoad; 7] {
    [
        sleg_sstr(b"filename", filename, VarTypes::SLE_STR),
        sle_var(
            b"ident.grfid",
            offset_of!(GRFConfig, ident) + offset_of!(GRFIdentifier, grfid),
            VarTypes::SLE_UINT32,
        ),
        sle_arr(
            b"ident.md5sum",
            offset_of!(GRFConfig, ident) + offset_of!(GRFIdentifier, md5sum),
            VarTypes::SLE_UINT8,
            MD5_HASH_BYTES as u16,
        ),
        sle_condvar(
            b"version",
            offset_of!(GRFConfig, version),
            VarTypes::SLE_UINT32,
            SaveLoadVersion::SLV_151,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_arr(
            b"param",
            PARAM.get().cast::<c_void>(),
            VarTypes::SLE_UINT32,
            u16::from(GRFConfig::MAX_NUM_PARAMS),
        ),
        sleg_var(
            b"num_params",
            NUM_PARAMS.get().cast::<c_void>(),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"palette",
            offset_of!(GRFConfig, palette),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_101,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// Original field order for `_newgrf_desc`.
static GRFCONFIG_SL_COMPAT: [SaveLoadCompat; 7] = [
    slc_var(b"filename"),
    slc_var(b"ident.grfid"),
    slc_var(b"ident.md5sum"),
    slc_var(b"version"),
    slc_var(b"param"),
    slc_var(b"num_params"),
    slc_var(b"palette"),
];

/// The `NewGRF` config.
pub(super) struct NgrfChunkHandler;

/// The chunk of the `NewGRF` config.
pub(super) static NGRF: NgrfChunkHandler = NgrfChunkHandler;

/// The config's operations, each a borrow of a live config of a list, or of one the
/// handler owns, that ends before it returns.
#[allow(
    unsafe_code,
    reason = "the live configs of the lists the handler walks"
)]
impl NgrfChunkHandler {
    /// `SaveParameters`: the filename and parameters of `config`, into the handler's local
    /// and statics.
    #[expect(
        unsafe_code,
        reason = "a live config of a list, or one the handler owns"
    )]
    fn save_parameters(config: *const GRFConfig, filename: &mut Vec<u8>) {
        // SAFETY: A live config of `_grfconfig`; the borrow ends with the copies.
        let config = unsafe { &*config };
        filename.clone_from(&config.filename.to_vec());

        /* Transfer config to fixed array, ensure unused entries are blanked. */
        // SAFETY: The statics are serialized by the game-state mutex; the borrows end here.
        let param = unsafe { &mut *PARAM.get() };
        param.fill(0);
        // `static_cast<uint8_t>(std::size(config.param))`.
        // SAFETY: As above.
        unsafe { *NUM_PARAMS.get() = config.param.len() as u8 };
        param[..config.param.len()].copy_from_slice(&config.param);
    }

    /// `LoadParameters`: the handler's filename and parameters, into `config`.
    #[expect(
        unsafe_code,
        reason = "a live config of a list, or one the handler owns"
    )]
    fn load_parameters(config: *mut GRFConfig, filename: &mut Vec<u8>) {
        // SAFETY: The config the handler owns; the borrow ends with the stores.
        let config = unsafe { &mut *config };
        config.filename = NativeVec::from_vec(std::mem::take(filename));

        /* Transfer used part of fixed array to config. */
        // SAFETY: The statics are serialized by the game-state mutex; the borrows end here.
        let (param, num_params) = unsafe { (&*PARAM.get(), *NUM_PARAMS.get()) };
        config.set_params(&param[..param.len().min(usize::from(num_params))]);
    }

    /// `c->flags.Any({GRFConfigFlag::Static, GRFConfigFlag::InitOnly})`.
    #[expect(
        unsafe_code,
        reason = "a live config of a list, or one the handler owns"
    )]
    fn is_static_or_init_only(config: *const GRFConfig) -> bool {
        // SAFETY: A live config of `_grfconfig`; a field-sized read.
        let flags = unsafe { (*config).flags };
        flags.any(
            GRFConfigFlags::from_element(GRFConfigFlag::Static)
                .with(GRFConfigFlags::from_element(GRFConfigFlag::InitOnly)),
        )
    }

    /// `SetSuitablePalette` of the config the handler owns.
    #[expect(
        unsafe_code,
        reason = "a live config of a list, or one the handler owns"
    )]
    fn set_suitable_palette(services: &OpenTTDSaveLoadServices, config: *mut GRFConfig) {
        // SAFETY: The config the handler owns; the borrow ends with the call, which reads
        // only the settings.
        unsafe { &mut *config }.set_suitable_palette(shared_services(services));
    }

    /// `LoadCommon`: load the rows of the chunk into `grfconfig`.
    fn load_common(services: &OpenTTDSaveLoadServices, grfconfig: *mut GRFConfigList) -> Status {
        let mut filename = Vec::new();
        let description = grfconfig_desc(&raw mut filename);
        let slt = sl_compat_table_header(services, &description, &GRFCONFIG_SL_COMPAT)?;

        clear_grf_config_list(grfconfig);
        while iterate_array(services)? != -1 {
            let c = new_config(GRFConfig::new(NativeVec::new()));
            /* A table without the field leaves the empty filename of a fresh config. */
            filename.clear();
            if let Err(status) = sl_object(services, c.cast(), &slt) {
                // The original's `unique_ptr` frees the config.
                delete_config(c);
                return Err(status);
            }
            if version_before(SaveLoadVersion::SLV_101) {
                Self::set_suitable_palette(services, c);
            }
            Self::load_parameters(c, &mut filename);
            append_to_grf_config_list(grfconfig, c);
        }
        Ok(())
    }
}

impl RustChunkHandler for NgrfChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"NGRF")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut filename = Vec::new();
        let description = grfconfig_desc(&raw mut filename);
        sl_table_header(services, &description)?;

        let mut index = 0;

        let list = grfconfig();
        for i in 0..list_len(list) {
            let c = list_at(list, i);
            if Self::is_static_or_init_only(c) {
                continue;
            }
            Self::save_parameters(c, &mut filename);
            set_array_index(index);
            index += 1;
            sl_object(services, c.cast(), &description)?;
        }
        Ok(())
    }

    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        Self::load_common(services, grfconfig())?;

        if crate::session::game_mode() == GameMode::GM_MENU {
            /* Intro game must not have NewGRF. */
            if list_len(grfconfig()) != 0 {
                return Err(corrupt("The intro game must not use NewGRF"));
            }

            /* Activate intro NewGRFs (townnames) */
            reset_grf_config(false);
        } else {
            /* Append static NewGRF configuration */
            append_static_grf_configs(grfconfig());
        }
        Ok(())
    }

    fn load_check(&self, services: &OpenTTDSaveLoadServices, _len: usize) -> Status {
        Self::load_common(services, services.load_check_grfconfig)
    }
}

#[cfg(test)]
mod ngrf_tests;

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
