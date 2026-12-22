/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `engine_sl.cpp`: code handling saving and loading of engines. Holds the `EIDS`, `ENGN` and
//! `ENGS` chunks and the staging the last two and the old loader fill before the engines
//! exist: a load reads the engine data into it, and [`copy_temp_engine_data`] copies it into
//! the engine pool after the `NewGRF`s are processed.
//!
//! The staging is the original's process-wide vector. Its records have no native shell and
//! are in no pool; a staged record's `index` is its position. Loading, the old loader and the
//! conversions after loading are serialized by the game-state mutex, and a staged record's
//! address expires when the staging grows or is reset, so no caller keeps one across either.
//! The handlers reach the engine pool through the company identity table the shared services
//! name.
#![deny(unsafe_code)]

use super::chunks::RustChunkHandler;
use super::descriptor::{
    SaveLoad, SaveLoadCompat, slc_null, slc_var, sle_condvar, sle_var, sleg_condsstr,
};
use super::header::{sl_compat_table_header, sl_table_header};
use super::object::sl_object;
use super::strings_sl::copy_from_old_name;
use super::{
    ChunkType, OpenTTDSaveLoadServices, SaveLoadVersion, Status, VarType, VarTypes, copy,
    iterate_array, set_array_index, version_before,
};
use crate::company_type::{CompanyID, CompanyMask};
use crate::engine::Lifecycle;
use crate::engine_capabilities::{Services as Capabilities, iterate};
use crate::engine_loading::EngineIDMapping;
use crate::engine_type::{EngineFlags, EngineID};
use crate::game_state::GameState;
use crate::services_assert::not_reached;
use crate::strings_type::StringID;
use crate::vehicle::EngineRef;
use crate::vehicle_type::VehicleType;
use std::mem::offset_of;

/// The engine capabilities table, which reaches the engine pool.
#[expect(unsafe_code, reason = "reads the process-lifetime service tables")]
fn capabilities(services: &OpenTTDSaveLoadServices) -> &'static Capabilities {
    // SAFETY: Native code installs the process-lifetime shared table in the codec's services
    // before any save or load; it names the process-lifetime company identity table.
    unsafe { &*((*services.shared).company_identity)() }.capabilities()
}

/// `_engine_desc`; `name` is the staged `_engine_name` of the row, which the codec reads or
/// writes and which outlives the table's use.
fn engine_desc(name: *mut Vec<u8>) -> [SaveLoad; 20] {
    [
        sle_condvar(
            b"intro_date",
            offset_of!(Lifecycle, intro_date),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_31,
        ),
        sle_condvar(
            b"intro_date",
            offset_of!(Lifecycle, intro_date),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_31,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"age",
            offset_of!(Lifecycle, age),
            VarTypes::SLE_FILE_U16.or(VarTypes::SLE_VAR_I32),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_31,
        ),
        sle_condvar(
            b"age",
            offset_of!(Lifecycle, age),
            VarTypes::SLE_INT32,
            SaveLoadVersion::SLV_31,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(
            b"reliability",
            offset_of!(Lifecycle, reliability),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"reliability_spd_dec",
            offset_of!(Lifecycle, reliability_spd_dec),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"reliability_start",
            offset_of!(Lifecycle, reliability_start),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"reliability_max",
            offset_of!(Lifecycle, reliability_max),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"reliability_final",
            offset_of!(Lifecycle, reliability_final),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"duration_phase_1",
            offset_of!(Lifecycle, duration_phase_1),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"duration_phase_2",
            offset_of!(Lifecycle, duration_phase_2),
            VarTypes::SLE_UINT16,
        ),
        sle_var(
            b"duration_phase_3",
            offset_of!(Lifecycle, duration_phase_3),
            VarTypes::SLE_UINT16,
        ),
        sle_var(b"flags", offset_of!(Lifecycle, flags), VarTypes::SLE_UINT8),
        sle_condvar(
            b"preview_asked",
            offset_of!(Lifecycle, preview_asked),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_179,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"preview_company",
            offset_of!(Lifecycle, preview_company),
            VarTypes::SLE_UINT8,
            SaveLoadVersion::SLV_179,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_var(
            b"preview_wait",
            offset_of!(Lifecycle, preview_wait),
            VarTypes::SLE_UINT8,
        ),
        sle_condvar(
            b"company_avail",
            offset_of!(Lifecycle, company_avail),
            VarTypes::SLE_FILE_U8.or(VarTypes::SLE_VAR_U16),
            SaveLoadVersion::SL_MIN_VERSION,
            SaveLoadVersion::SLV_104,
        ),
        sle_condvar(
            b"company_avail",
            offset_of!(Lifecycle, company_avail),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_104,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sle_condvar(
            b"company_hidden",
            offset_of!(Lifecycle, company_hidden),
            VarTypes::SLE_UINT16,
            SaveLoadVersion::SLV_193,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
        sleg_condsstr(
            b"name",
            name,
            VarTypes::SLE_STR,
            SaveLoadVersion::SLV_84,
            SaveLoadVersion::SL_MAX_VERSION,
        ),
    ]
}

/// Original field order for `_engine_desc`.
static ENGINE_SL_COMPAT: [SaveLoadCompat; 21] = [
    slc_var(b"intro_date"),
    slc_var(b"age"),
    slc_var(b"reliability"),
    slc_var(b"reliability_spd_dec"),
    slc_var(b"reliability_start"),
    slc_var(b"reliability_max"),
    slc_var(b"reliability_final"),
    slc_var(b"duration_phase_1"),
    slc_var(b"duration_phase_2"),
    slc_var(b"duration_phase_3"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_121),
    slc_var(b"flags"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_179),
    slc_var(b"preview_asked"),
    slc_var(b"preview_company"),
    slc_var(b"preview_wait"),
    slc_null(1, SaveLoadVersion::SL_MIN_VERSION, SaveLoadVersion::SLV_45),
    slc_var(b"company_avail"),
    slc_var(b"company_hidden"),
    slc_var(b"name"),
    slc_null(16, SaveLoadVersion::SLV_2, SaveLoadVersion::SLV_144),
];

/// `std::vector<Engine>` of the load's engine data.
struct TempEngine {
    engines: Vec<Lifecycle>,
}

/// `_temp_engine`.
static TEMP_ENGINE: GameState<TempEngine> = GameState::new(TempEngine {
    engines: Vec::new(),
});

/// Run `f` on `_temp_engine`; `f` calls nothing that reaches the staging again.
#[expect(
    unsafe_code,
    reason = "the one borrow of the process-wide staging, under the module's contract"
)]
fn with_temp_engine<R>(f: impl FnOnce(&mut Vec<Lifecycle>) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends before `f` returns to the caller.
    f(unsafe { &mut (*TEMP_ENGINE.get()).engines })
}

/// The `index` of the engine staged at `position`. The original never sets a staged engine's
/// index, though `StartupOneEngine` seeds from it when the old loader starts a default
/// engine (#1252); its position is the ID of the engine it is copied to.
fn staged_index(position: usize) -> EngineID {
    EngineID::from_base(u16::try_from(position).unwrap_or(EngineID::Invalid.base()))
}

/// `GetTempDataEngine`: the staged engine `index`, appended in its default state when it is
/// the first past the end. The record stays at its address until the next append or reset.
pub(super) fn get_temp_data_engine(index: EngineID) -> EngineRef {
    let position = usize::from(index.base());
    with_temp_engine(|engines| {
        if position == engines.len() {
            let mut engine = Lifecycle::default();
            engine.index = staged_index(position);
            engines.push(engine);
        }
        match engines.get_mut(position) {
            Some(engine) => EngineRef::of(std::ptr::from_mut(engine)),
            None => not_reached(),
        }
    })
}

/// `ResetTempEngineData`.
pub(crate) fn reset_temp_engine_data() {
    with_temp_engine(|engines| *engines = Vec::new());
}

/// `CopyTempEngineData`: copy data from temporary engine array into the real engine pool.
pub(crate) fn copy_temp_engine_data(s: &Capabilities) {
    for e in iterate(s) {
        if usize::from(e.index().base()) >= with_temp_engine(|engines| engines.len()) {
            break;
        }

        let se = get_temp_data_engine(e.index());
        e.set_intro_date(se.intro_date());
        e.set_age(se.age());
        e.set_reliability(se.reliability());
        e.set_reliability_spd_dec(se.reliability_spd_dec());
        e.set_reliability_start(se.reliability_start());
        e.set_reliability_max(se.reliability_max());
        e.set_reliability_final(se.reliability_final());
        e.set_duration_phase_1(se.duration_phase_1());
        e.set_duration_phase_2(se.duration_phase_2());
        e.set_duration_phase_3(se.duration_phase_3());
        e.set_flags(se.flags());
        e.set_preview_asked(se.preview_asked());
        e.set_preview_company(se.preview_company());
        e.set_preview_wait(se.preview_wait());
        e.set_company_avail(se.company_avail());
        e.set_company_hidden(se.company_hidden());
        e.set_name(se.name());
    }

    reset_temp_engine_data();
}

/// The `ENGN` chunk.
pub(super) struct EngnChunkHandler;
pub(super) static ENGN: EngnChunkHandler = EngnChunkHandler;

impl RustChunkHandler for EngnChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ENGN")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut name = Vec::new();
        let name = &raw mut name;
        let desc = engine_desc(name);
        sl_table_header(services, &desc)?;

        for e in iterate(capabilities(services)) {
            set_array_index(u32::from(e.index().base()));
            set_staged_name(name, e.name());
            sl_object(services, e.as_ptr().cast_mut().cast(), &desc)?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`static_cast<EngineID>(index)` of the `int` array index"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let mut name = Vec::new();
        let name = &raw mut name;
        let slt = sl_compat_table_header(services, &engine_desc(name), &ENGINE_SL_COMPAT)?;

        /* As engine data is loaded before engines are initialized we need to load
         * this information into a temporary array. This is then copied into the
         * engine pool after processing NewGRFs by CopyTempEngineData(). */
        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let e = get_temp_data_engine(EngineID::from_base(index as u16));
            // The engine takes the row's name on the error path too, with what was read.
            set_staged_name(name, e.name());
            let result = sl_object(services, e.as_ptr().cast_mut().cast(), &slt);
            e.set_name(take_staged_name(name));
            result?;

            if version_before(SaveLoadVersion::SLV_179) {
                /* preview_company_rank was replaced with preview_company and preview_asked.
                 * Just cancel any previews. */
                // ENGINE_OFFER_WINDOW_OPEN
                e.set_flags(EngineFlags::from_base(e.flags().base() & !(1 << 2)));
                e.set_preview_company(CompanyID::Invalid);
                e.set_preview_asked(*CompanyMask::default().set_all());
            }
        }
        Ok(())
    }
}

/// `_engine_name = text`, between codec calls.
#[expect(unsafe_code, reason = "a store to the caller's live row name")]
fn set_staged_name(name: *mut Vec<u8>, text: Vec<u8>) {
    // SAFETY: The handler's local, which outlives its table; the codec holds no borrow of it
    // between calls.
    unsafe { *name = text };
}

/// The row's `_engine_name`, moved out between codec calls.
#[expect(unsafe_code, reason = "a move out of the caller's live row name")]
fn take_staged_name(name: *mut Vec<u8>) -> Vec<u8> {
    // SAFETY: As `set_staged_name`.
    unsafe { std::mem::take(&mut *name) }
}

/// The `ENGS` chunk.
pub(super) struct EngsChunkHandler;
pub(super) static ENGS: EngsChunkHandler = EngsChunkHandler;

impl RustChunkHandler for EngsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"ENGS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_READONLY
    }

    #[expect(unsafe_code, reason = "copies into the local array")]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        /* Load old separate String ID list into a temporary array. This
         * was always 256 entries. */
        let mut names = [StringID::from_base(0); 256];

        // SAFETY: `names` holds 256 values of `SLE_VAR_U32`, `StringID`'s representation.
        unsafe {
            copy(
                services,
                names.as_mut_ptr().cast(),
                names.len(),
                VarType::from(VarTypes::SLE_STRINGID),
            )?;
        }

        /* Copy each string into the temporary engine array. */
        let mut engine = EngineID::Begin;
        for name in names {
            get_temp_data_engine(engine).set_name(copy_from_old_name(name));
            engine.increment();
        }
        Ok(())
    }
}

/// Save and load the mapping between the engine id in the pool, and the grf file it came from.
static ENGINE_ID_MAPPING_DESC: [SaveLoad; 4] = [
    sle_var(
        b"grfid",
        offset_of!(EngineIDMapping, grfid),
        VarTypes::SLE_UINT32,
    ),
    sle_var(
        b"internal_id",
        offset_of!(EngineIDMapping, internal_id),
        VarTypes::SLE_UINT16,
    ),
    sle_var(
        b"type",
        offset_of!(EngineIDMapping, r#type),
        VarTypes::SLE_UINT8,
    ),
    sle_var(
        b"substitute_id",
        offset_of!(EngineIDMapping, substitute_id),
        VarTypes::SLE_UINT8,
    ),
];

/// Original field order for `_engine_id_mapping_desc`.
static ENGINE_ID_MAPPING_SL_COMPAT: [SaveLoadCompat; 4] = [
    slc_var(b"grfid"),
    slc_var(b"internal_id"),
    slc_var(b"type"),
    slc_var(b"substitute_id"),
];

/// The `EIDS` chunk.
pub(super) struct EidsChunkHandler;
pub(super) static EIDS: EidsChunkHandler = EidsChunkHandler;

impl RustChunkHandler for EidsChunkHandler {
    fn id(&self) -> u32 {
        u32::from_be_bytes(*b"EIDS")
    }

    fn r#type(&self) -> ChunkType {
        ChunkType::CH_TABLE
    }

    fn save(&self, services: &OpenTTDSaveLoadServices) -> Status {
        sl_table_header(services, &ENGINE_ID_MAPPING_DESC)?;

        /* Combine per-type mappings into single list for all types. */
        let mut temp = Vec::new();
        for r#type in VehicleType::range(VehicleType::VEH_BEGIN, VehicleType::VEH_COMPANY_END) {
            temp.extend_from_slice(crate::engine_loading::mappings(r#type));
        }

        /* Sort combined list by EngineID */
        temp.sort_by_key(|eid| eid.engine);

        for eid in &mut temp {
            set_array_index(u32::from(eid.engine));
            sl_object(
                services,
                std::ptr::from_mut(eid).cast(),
                &ENGINE_ID_MAPPING_DESC,
            )?;
        }
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "`static_cast<EngineID>(index)` of the `int` array index"
    )]
    fn load(&self, services: &OpenTTDSaveLoadServices) -> Status {
        let slt = sl_compat_table_header(
            services,
            &ENGINE_ID_MAPPING_DESC,
            &ENGINE_ID_MAPPING_SL_COMPAT,
        )?;

        crate::engine_loading::clear_mapping();

        loop {
            let index = iterate_array(services)?;
            if index == -1 {
                break;
            }
            let mut eid = EngineIDMapping::default();
            sl_object(services, (&raw mut eid).cast(), &slt)?;
            crate::engine_loading::set_id(
                VehicleType::from_underlying(eid.r#type),
                eid.internal_id,
                eid.grfid,
                eid.substitute_id,
                EngineID::from_base(index as u16),
            );
        }
        Ok(())
    }
}

/* Facades for the native callers. */

/// `CopyTempEngineData`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_copy_temp_data(s: &Capabilities) {
    copy_temp_engine_data(s);
}

/// `ResetTempEngineData`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_engine_reset_temp_data() {
    reset_temp_engine_data();
}

#[cfg(test)]
mod tests;
